use jni::{
    JNIEnv,
    objects::{JByteArray, JClass, JString},
    sys::{JNI_FALSE, JNI_TRUE, jboolean, jint, jlong, jstring},
};
use ssh_build_core::{Auth, Connection, Event, FileAction, Mode, Profile, Settings, Transcript};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, OnceLock};

struct Sessions {
    next: jlong,
    by_id: BTreeMap<jlong, Session>,
}

struct Session {
    connection: Connection,
    transcript: Transcript,
}

fn sessions() -> MutexGuard<'static, Sessions> {
    static SESSIONS: OnceLock<Mutex<Sessions>> = OnceLock::new();
    SESSIONS
        .get_or_init(|| {
            Mutex::new(Sessions {
                next: 1,
                by_id: BTreeMap::new(),
            })
        })
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

fn text(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Result<String, String> {
    env.get_string(value)
        .map(Into::into)
        .map_err(|error| error.to_string())
}

fn profile(
    env: &mut JNIEnv<'_>,
    host: &JString<'_>,
    port: &JString<'_>,
    user: &JString<'_>,
) -> Result<Profile, String> {
    Profile::new(&text(env, host)?, &text(env, port)?, &text(env, user)?)
}

fn settings(env: &mut JNIEnv<'_>, location: &JString<'_>) -> Result<(PathBuf, Settings), String> {
    let path = PathBuf::from(text(env, location)?);
    let value =
        Settings::open(&path).map_err(|error| format!("无法读取连接设置（{}）", error.kind()))?;
    Ok((path, value))
}

fn string_result(env: &mut JNIEnv<'_>, result: Result<Option<String>, String>) -> jstring {
    match result {
        Ok(Some(value)) => env
            .new_string(value)
            .map(|value| value.into_raw())
            .unwrap_or(null_mut()),
        Ok(None) => null_mut(),
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error);
            null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_open(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    location: JString<'_>,
    host: JString<'_>,
    port: JString<'_>,
    user: JString<'_>,
    secret: JByteArray<'_>,
    key: JByteArray<'_>,
    columns: jint,
    rows: jint,
    mode: jint,
    ca: JString<'_>,
) -> jlong {
    let result: Result<jlong, String> = (|| {
        let profile = profile(&mut env, &host, &port, &user)?;
        let (_, settings) = settings(&mut env, &location)?;
        let mut sessions = sessions();
        if sessions.by_id.len() >= 12 {
            return Err("最多同时保留 12 个会话。".into());
        }
        let secret = env
            .convert_byte_array(secret)
            .map_err(|error| error.to_string())?;
        let key = env
            .convert_byte_array(key)
            .map_err(|error| error.to_string())?;
        let auth = if key.is_empty() {
            Auth::password(secret)
        } else {
            Auth::private_key(key, secret)
        };
        let pin = settings.trusted_hosts.get(&profile.endpoint()).cloned();
        let size = (columns.clamp(1, 1000) as u16, rows.clamp(1, 500) as u16);
        let ca = text(&mut env, &ca)?;
        let ca = (!ca.is_empty()).then(|| PathBuf::from(ca));
        let connection =
            Connection::open_with_ca(profile, auth, pin, size, Mode::from_index(mode), ca)
                .map_err(|error| error.to_string())?;
        let id = sessions.next;
        sessions.next += 1;
        sessions.by_id.insert(
            id,
            Session {
                connection,
                transcript: Transcript::default(),
            },
        );
        Ok(id)
    })();
    match result {
        Ok(id) => id,
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_files(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
    action: jint,
    first: JString<'_>,
    second: JString<'_>,
) -> jboolean {
    let result: Result<FileAction, String> = (|| {
        let first = text(&mut env, &first)?;
        Ok(match action {
            0 => FileAction::List(first),
            1 => FileAction::Mkdir(first),
            2 => FileAction::Download {
                remote: first,
                local: PathBuf::from(text(&mut env, &second)?),
            },
            3 => FileAction::Upload {
                remote: first,
                local: PathBuf::from(text(&mut env, &second)?),
            },
            4 => FileAction::Rename {
                source: first,
                target: text(&mut env, &second)?,
            },
            5 | 6 => FileAction::Remove {
                path: first,
                directory: action == 6,
            },
            _ => return Err("未知文件操作。".into()),
        })
    })();
    match result {
        Ok(action) => {
            if sessions()
                .by_id
                .get(&id)
                .is_some_and(|session| session.connection.file(action))
            {
                JNI_TRUE
            } else {
                JNI_FALSE
            }
        }
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error);
            JNI_FALSE
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_poll(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
) -> jstring {
    let result = sessions()
        .by_id
        .get_mut(&id)
        .and_then(|session| {
            session.connection.poll().map(|event| {
                match &event {
                    Event::Output { text } => {
                        session.transcript.append(text);
                        return Ok("{\"type\":\"output\"}".into());
                    }
                    Event::Error { message } => {
                        session.transcript.append(&format!("\r\n{message}\r\n"))
                    }
                    _ => {}
                }
                serde_json::to_string(&event).map_err(|error| error.to_string())
            })
        })
        .transpose();
    string_result(&mut env, result)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_transcript(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
) -> jstring {
    let result = sessions()
        .by_id
        .get(&id)
        .map(|session| session.transcript.render("\n"));
    string_result(&mut env, Ok(result))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_input(
    env: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
    bytes: JByteArray<'_>,
) -> jboolean {
    let Some(bytes) = env.convert_byte_array(bytes).ok() else {
        return JNI_FALSE;
    };
    if sessions()
        .by_id
        .get(&id)
        .is_some_and(|session| session.connection.input(bytes))
    {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_resize(
    _: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
    columns: jint,
    rows: jint,
) {
    if let Some(session) = sessions().by_id.get(&id) {
        session
            .connection
            .resize(columns.clamp(1, 1000) as u16, rows.clamp(1, 500) as u16);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_forward(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
    local: jint,
    host: JString<'_>,
    port: JString<'_>,
    start: jboolean,
) {
    let result: Result<(), String> = (|| {
        let sessions = sessions();
        let session = sessions.by_id.get(&id).ok_or("SSH 会话已结束。")?;
        if start == JNI_TRUE {
            let local = u16::try_from(local).map_err(|_| "本地端口无效。")?;
            session.connection.start_forward(
                local,
                &text(&mut env, &host)?,
                &text(&mut env, &port)?,
            )
        } else if session.connection.stop_forward() {
            Ok(())
        } else {
            Err("转发命令队列繁忙。".into())
        }
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", error);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_close(
    _: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
) {
    sessions().by_id.remove(&id);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_trust(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    id: jlong,
    location: JString<'_>,
    endpoint: JString<'_>,
    fingerprint: JString<'_>,
    accepted: jboolean,
) {
    let result: Result<bool, String> = (|| {
        if accepted != JNI_TRUE {
            return Ok(false);
        }
        let endpoint = text(&mut env, &endpoint)?;
        let fingerprint = text(&mut env, &fingerprint)?;
        let path = PathBuf::from(text(&mut env, &location)?);
        Settings::update(&path, |settings| settings.trust(endpoint, fingerprint))
            .map_err(|error| error.to_string())?;
        Ok(true)
    })();
    if let Some(session) = sessions().by_id.get(&id) {
        session.connection.trust(matches!(result, Ok(true)));
    }
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", error);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_profiles(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    location: JString<'_>,
) -> jstring {
    let result = settings(&mut env, &location).and_then(|(_, settings)| {
        serde_json::to_string(&settings.profiles)
            .map(Some)
            .map_err(|error| error.to_string())
    });
    string_result(&mut env, result)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_sshbuild_client_Native_saveProfile(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    location: JString<'_>,
    host: JString<'_>,
    port: JString<'_>,
    user: JString<'_>,
    mode: jint,
    remove: jboolean,
) {
    let result = (|| {
        let mut profile = profile(&mut env, &host, &port, &user)?;
        profile.mode = Mode::from_index(mode);
        let path = PathBuf::from(text(&mut env, &location)?);
        Settings::update(&path, |settings| {
            if remove == JNI_TRUE {
                settings.profiles.retain(|entry| entry != &profile);
            } else if !settings.profiles.contains(&profile) {
                settings.profiles.push(profile);
            }
            Ok(())
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", error);
    }
}
