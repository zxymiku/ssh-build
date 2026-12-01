package org.sshbuild.client

import java.nio.file.Files
import kotlin.io.path.readText

fun main() {
    val folder = Files.createTempDirectory("ssh-build-jni")
    val path = folder.resolve("settings.json")
    try {
        check(Native.profiles(path.toString()) == "[]")
        Native.saveProfile(path.toString(), "EXAMPLE.COM.", "21", "fixture", 3, false)
        val profiles = Native.profiles(path.toString())
        check(profiles.contains("\"host\":\"example.com\""))
        check(profiles.contains("\"mode\":\"explicit_ftps\""))
        val invalid = runCatching { Native.saveProfile(path.toString(), "test.invalid", "65536", "test", 0, false) }
        check(invalid.exceptionOrNull() is IllegalStateException)
        check(path.readText().contains("example.com"))
        Native.saveProfile(path.toString(), "example.com", "21", "fixture", 3, true)
        check(Native.profiles(path.toString()) == "[]")
        println("Kotlin/JNI shared settings save, read, validation and delete passed on the Windows JVM.")
    } finally {
        Files.deleteIfExists(path)
        Files.deleteIfExists(folder.resolve("settings.lock"))
        Files.deleteIfExists(folder)
    }
}
