package org.sshbuild.client

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.inputmethod.EditorInfo
import android.widget.Button
import android.widget.ArrayAdapter
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

class MainActivity : Activity() {
    private data class Session(
        val id: Long, val label: String, val mode: Int, var status: String = "正在连接",
        var live: Boolean = true, var ready: Boolean = false,
        var error: Boolean = false, var content: String = "", var busy: Boolean = false,
        var path: String = ".", val entries: MutableList<JSONObject> = mutableListOf(),
        var staged: File? = null, var destination: Uri? = null,
        var forwardPort: Int? = null,
    )

    private val handler = Handler(Looper.getMainLooper())
    private val sessions = mutableListOf<Session>()
    private var current: Session? = null
    private var activeTrust: AlertDialog? = null
    private var keyUri: Uri? = null
    private var terminalSize = 80 to 24
    private val protocols = arrayOf("SSH", "SFTP", "FTP", "显式 FTPS", "隐式 FTPS")
    private val profileModes = arrayOf("terminal", "sftp", "ftp", "explicit_ftps", "implicit_ftps")
    private var mode = 0
    private var pickerSession: Session? = null
    private var pickerRemote: String? = null
    private lateinit var location: String
    private lateinit var form: ScrollView
    private lateinit var formAction: Button
    private lateinit var protocolAction: Button
    private lateinit var host: EditText
    private lateinit var port: EditText
    private lateinit var user: EditText
    private lateinit var secret: EditText
    private lateinit var keyAction: Button
    private lateinit var status: TextView
    private lateinit var terminalScroll: ScrollView
    private lateinit var terminal: TextView
    private lateinit var input: EditText
    private lateinit var sendAction: Button
    private lateinit var interruptAction: Button
    private lateinit var stopAction: Button
    private lateinit var forwardAction: Button
    private lateinit var files: LinearLayout
    private lateinit var filePath: EditText
    private lateinit var fileRows: ListView
    private lateinit var fileAdapter: ArrayAdapter<String>
    private lateinit var fileControls: List<View>

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        location = noBackupFilesDir.resolve("settings.json").absolutePath
        val root = column().apply { setBackgroundColor(color(R.color.surface)) }
        root.setOnApplyWindowInsetsListener { view, insets ->
            if (android.os.Build.VERSION.SDK_INT >= 30) {
                val system = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                val ime = insets.getInsets(WindowInsets.Type.ime())
                view.setPadding(system.left + dp(16), system.top + dp(8), system.right + dp(16), maxOf(system.bottom, ime.bottom) + dp(8))
            } else {
                @Suppress("DEPRECATION")
                view.setPadding(insets.systemWindowInsetLeft + dp(16), insets.systemWindowInsetTop + dp(8),
                    insets.systemWindowInsetRight + dp(16), insets.systemWindowInsetBottom + dp(8))
            }
            insets
        }
        @Suppress("DEPRECATION")
        if (android.os.Build.VERSION.SDK_INT < 35) window.decorView.systemUiVisibility =
            View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or
                View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        val header = row()
        header.addView(label("SSH Build", 24f).apply { setTypeface(null, Typeface.BOLD) }, weight())
        formAction = button("快速连接") { setFormVisible(form.visibility != View.VISIBLE) }
        header.addView(formAction)
        root.addView(header)

        form = ScrollView(this).apply { isFillViewport = true }
        val fields = column().apply {
            background = shape(R.color.surface_container, 16)
            setPadding(dp(16), dp(12), dp(16), dp(8))
        }
        host = edit("主机或 IP", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI, 253)
        port = edit("端口", InputType.TYPE_CLASS_NUMBER, 5).apply { setText("22") }
        val address = row()
        address.addView(host, weight())
        address.addView(port, LinearLayout.LayoutParams(dp(76), dp(48)).apply { marginStart = dp(8) })
        fields.addView(address)
        user = edit("用户名", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 255)
        secret = edit("密码或密钥口令", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD, 2048).apply {
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            isSaveEnabled = false
        }
        fields.addView(user, spaced())
        fields.addView(secret, spaced())
        val keyRow = row()
        keyAction = button("选择私钥") { pickKey() }
        protocolAction = button("SSH ▾") {
            AlertDialog.Builder(this).setTitle("连接协议").setSingleChoiceItems(protocols, mode) { dialog, selected ->
                setProtocol(selected, true)
                dialog.dismiss()
            }.show()
        }
        keyRow.addView(protocolAction, weight())
        keyRow.addView(keyAction, weight())
        keyRow.addView(button("清除") { clearKey() })
        fields.addView(keyRow, spaced())
        val formButtons = row()
        formButtons.addView(button("连接", true, ::connect), weight())
        formButtons.addView(button("保存") { saveProfile(false) })
        formButtons.addView(button("已保存连接", action = ::showProfiles))
        fields.addView(formButtons, spaced())
        form.addView(fields)
        root.addView(form, LinearLayout.LayoutParams(-1, dp(282)))

        val section = row()
        status = label("未连接", 14f).apply { accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE }
        section.addView(status, weight())
        forwardAction = button("转发", action = ::showForward)
        section.addView(forwardAction)
        section.addView(button("切换会话", action = ::showSessions))
        root.addView(section)
        terminal = TextView(this).apply {
            setTextColor(color(R.color.on_terminal))
            typeface = Typeface.MONOSPACE
            textSize = 14f
            setTextIsSelectable(true)
            setPadding(dp(12), dp(12), dp(12), dp(12))
            text = "连接到主机后，远端 Shell 输出将在这里显示。"
        }
        terminalScroll = ScrollView(this).apply {
            background = shape(R.color.terminal, 16)
            clipToOutline = true
            isFillViewport = true
            addView(terminal, FrameLayout.LayoutParams(-1, -2))
            addOnLayoutChangeListener { view, l, t, r, b, oldL, oldT, oldR, oldB ->
                if (r - l != oldR - oldL || b - t != oldB - oldT) {
                    terminalSize = ((view.width - dp(24)) / terminal.paint.measureText("M")).toInt().coerceAtLeast(1) to
                        ((view.height - dp(24)) / terminal.lineHeight).coerceAtLeast(1)
                    resizeCurrent()
                }
            }
        }
        root.addView(terminalScroll, LinearLayout.LayoutParams(-1, 0, 1f))
        files = column()
        val directory = row()
        filePath = edit("远端路径", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 4096)
        directory.addView(filePath, weight())
        val openPath = button("打开路径") { current?.let { submitFile(it, 0, filePath.text.toString()) } }
        directory.addView(openPath)
        files.addView(directory)
        fileAdapter = ArrayAdapter(this, android.R.layout.simple_list_item_1, mutableListOf())
        fileRows = ListView(this).apply {
            adapter = fileAdapter
            setOnItemClickListener { _, _, index, _ -> current?.let { session -> showEntry(session, session.entries[index]) } }
        }
        files.addView(fileRows, LinearLayout.LayoutParams(-1, 0, 1f))
        val fileToolbar = row()
        val newFolder = button("新建目录") {
            val session = current ?: return@button
            val name = edit("目录名称", InputType.TYPE_CLASS_TEXT, 255)
            AlertDialog.Builder(this).setTitle("新建远端目录").setView(name).setNegativeButton("取消", null)
                .setPositiveButton("新建") { _, _ -> handle { submitFile(session, 1, child(session, name.text.toString())) } }.show()
        }
        val upload = button("上传文件", action = ::pickUpload)
        fileToolbar.addView(newFolder)
        fileToolbar.addView(upload)
        files.addView(fileToolbar)
        fileControls = listOf(filePath, fileRows, openPath, newFolder, upload)
        root.addView(files, LinearLayout.LayoutParams(-1, 0, 1f))
        val actions = row().apply { setPadding(0, dp(8), 0, 0) }
        input = edit("远端输入", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 16000).apply {
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            isSaveEnabled = false
            imeOptions = EditorInfo.IME_ACTION_SEND
            setOnEditorActionListener { _, action, _ ->
                if (action == EditorInfo.IME_ACTION_SEND) { sendLine(); true } else false
            }
        }
        actions.addView(input, weight())
        sendAction = button("发送", true, ::sendLine)
        interruptAction = button("Ctrl+C") { send(byteArrayOf(3)) }
        stopAction = button("断开", action = ::disconnect)
        for (button in listOf(sendAction, interruptAction, stopAction)) actions.addView(button)
        root.addView(actions)
        setContentView(root)
        render()
    }

    override fun onStart() { super.onStart(); handler.post(poll) }
    override fun onStop() { handler.removeCallbacks(poll); super.onStop() }

    override fun onDestroy() {
        handler.removeCallbacks(poll)
        sessions.filter { it.live }.forEach { Native.close(it.id); releaseFile(it) }
        super.onDestroy()
    }

    private val poll = object : Runnable {
        override fun run() {
            if (activeTrust == null) {
                monitor@ for (session in sessions) {
                    if (!session.live) continue
                    var changed = false
                    for (index in 0 until 8) {
                        val event = Native.poll(session.id)?.let(::JSONObject) ?: break
                        when (event.getString("type")) {
                            "trust" -> { confirmTrust(session, event); break@monitor }
                            "connected" -> { session.status = "已连接 · ${event.getString("endpoint")}"; session.ready = true }
                            "output" -> changed = true
                            "files_ready" -> { session.ready = true; submitFile(session, 0, ".") }
                            "directory" -> {
                                val items = event.getJSONArray("entries")
                                for (i in 0 until items.length()) {
                                    if (session.entries.size >= 50_000) break
                                    val item = items.getJSONObject(i)
                                    session.entries.add(item)
                                    if (session === current) fileAdapter.add(displayEntry(item))
                                }
                            }
                            "transfer" -> session.status = "已传输 ${event.getLong("bytes")} B"
                            "file_status" -> fileFinished(session, event)
                            "forward_status" -> {
                                session.error = event.getBoolean("failed")
                                session.status = event.getString("message")
                                if (!session.error || !event.isNull("local_port"))
                                    session.forwardPort = if (event.isNull("local_port")) null else event.getInt("local_port")
                            }
                            "error" -> { session.status = "连接失败"; session.error = true; changed = true }
                            "closed" -> {
                                if (changed) session.content = Native.transcript(session.id).orEmpty()
                                Native.close(session.id)
                                session.live = false
                                session.ready = false
                                session.forwardPort = null
                                releaseFile(session)
                                if (!session.error) session.status = "远端会话已关闭"
                                changed = false
                                break
                            }
                        }
                    }
                    if (changed) session.content = Native.transcript(session.id).orEmpty()
                }
                render()
            }
            handler.postDelayed(this, if (sessions.any { it.live }) 50 else 400)
        }
    }

    private fun connect() {
        if (mode == 2) {
            AlertDialog.Builder(this).setTitle("允许明文 FTP？")
                .setMessage("此连接会以明文发送用户名、密码和文件。")
                .setNegativeButton("取消", null).setPositiveButton("继续") { _, _ -> openConnection() }.show()
        } else openConnection()
    }

    private fun setProtocol(value: Int, defaultPort: Boolean) {
        mode = value
        protocolAction.text = "${protocols[mode]} ▾"
        keyAction.isEnabled = value < 2
        if (value >= 2) clearKey()
        if (defaultPort && port.text.toString() in listOf("", "21", "22", "990")) {
            port.setText(when (value) { 2, 3 -> "21"; 4 -> "990"; else -> "22" })
        }
    }

    private fun openConnection() = handle {
        val replacing = if (sessions.size >= 12) sessions.firstOrNull { !it.live }
            ?: error("最多同时保留 12 个会话。") else null
        val auth = secret.text.toString().toByteArray()
        secret.text.clear()
        var key = ByteArray(0)
        val id = try {
            key = keyUri?.let(::readKey) ?: ByteArray(0)
            val ca = if (mode >= 3) prepareCa() else ""
            Native.open(location, host.text.toString(), port.text.toString(), user.text.toString(), auth, key, terminalSize.first, terminalSize.second, mode, ca)
        } finally { auth.fill(0); key.fill(0) }
        if (replacing != null) sessions.remove(replacing)
        val session = Session(id, "${protocols[mode]} · ${user.text}@${host.text}:${port.text}", mode)
        sessions.add(session)
        current = session
        input.text.clear()
        renderFiles(session)
        setFormVisible(false)
        render()
    }

    private fun prepareCa(): String {
        val version = packageManager.getPackageInfo(packageName, 0).longVersionCode
        val bundle = noBackupFilesDir.resolve("ca-bundle-$version.pem")
        if (!bundle.isFile) {
            val temporary = File.createTempFile("ca-bundle-", ".pem", noBackupFilesDir)
            try {
                assets.open("ca-bundle.pem").use { input -> temporary.outputStream().use { input.copyTo(it) } }
                java.nio.file.Files.move(temporary.toPath(), bundle.toPath(), java.nio.file.StandardCopyOption.ATOMIC_MOVE)
            } finally { temporary.delete() }
        }
        return bundle.absolutePath
    }

    private fun saveProfile(remove: Boolean) = handle {
        Native.saveProfile(location, host.text.toString(), port.text.toString(), user.text.toString(), mode, remove)
        status.text = if (remove) "已删除连接" else "已保存连接"
    }

    private fun showProfiles() = handle {
        val entries = JSONArray(Native.profiles(location))
        val names = Array(entries.length()) { index ->
            val item = entries.getJSONObject(index)
            val protocol = profileModes.indexOf(item.optString("mode")).coerceAtLeast(0)
            "${protocols[protocol]} · ${item.getString("user")}@${item.getString("host")}:${item.getInt("port")}"
        }
        if (names.isEmpty()) {
            AlertDialog.Builder(this).setMessage("暂无已保存连接").setPositiveButton("关闭", null).show()
        } else {
            AlertDialog.Builder(this).setTitle("已保存连接").setItems(names) { _, index ->
                val entry = entries.getJSONObject(index)
                host.setText(entry.getString("host"))
                port.setText(entry.getInt("port").toString())
                user.setText(entry.getString("user"))
                setProtocol(profileModes.indexOf(entry.optString("mode")).coerceAtLeast(0), false)
                secret.text.clear()
                clearKey()
                AlertDialog.Builder(this).setTitle(names[index]).setPositiveButton("载入", null)
                    .setNeutralButton("删除") { _, _ -> saveProfile(true) }.show()
            }.show()
        }
    }

    private fun showSessions() {
        if (sessions.isEmpty()) return
        val labels = sessions.map { "${it.label} · ${it.status}" }.toTypedArray()
        val selection = current?.let { sessions.indexOf(it) } ?: -1
        AlertDialog.Builder(this).setTitle("切换会话").setSingleChoiceItems(labels, selection) { dialog, index ->
            current = sessions[index]
            input.text.clear()
            renderFiles(sessions[index])
            render()
            resizeCurrent()
            dialog.dismiss()
        }.setNegativeButton("关闭", null).show()
    }

    private fun confirmTrust(session: Session, event: JSONObject) {
        val endpoint = event.getString("endpoint")
        val fingerprint = event.getString("fingerprint")
        val body = label("$endpoint\n\n$fingerprint\n\n与服务器管理员核对指纹，再保存信任。", 16f).apply {
            setPadding(dp(24), dp(16), dp(24), dp(4))
            setTextIsSelectable(true)
        }
        fun reply(accepted: Boolean) = handle { Native.trust(session.id, location, endpoint, fingerprint, accepted) }
        activeTrust = AlertDialog.Builder(this).setTitle("核对 SSH 主机指纹").setView(body)
            .setPositiveButton("信任并继续") { _, _ -> reply(true) }
            .setNegativeButton("取消") { _, _ -> reply(false) }
            .setOnCancelListener { reply(false) }
            .setOnDismissListener { activeTrust = null }.show()
    }

    private fun setFormVisible(visible: Boolean) {
        form.visibility = if (visible) View.VISIBLE else View.GONE
        formAction.text = if (visible) "收起连接" else "快速连接"
    }

    private fun resizeCurrent() { current?.takeIf { it.ready }?.let { Native.resize(it.id, terminalSize.first, terminalSize.second) } }

    private fun showForward() = handle {
        val session = current?.takeIf { it.ready && it.mode == 0 } ?: return@handle
        if (session.forwardPort != null) {
            Native.forward(session.id, 0, "", "", false)
        } else {
            val fields = column().apply { setPadding(dp(24), dp(8), dp(24), dp(8)) }
            val local = edit("本地端口", InputType.TYPE_CLASS_NUMBER, 5).apply { setText("8080") }
            val host = edit("目标主机", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI, 253).apply { setText("127.0.0.1") }
            val port = edit("目标端口", InputType.TYPE_CLASS_NUMBER, 5).apply { setText("80") }
            for (field in listOf(local, host, port)) fields.addView(field, spaced())
            AlertDialog.Builder(this).setTitle("SSH 本地转发").setView(fields).setNegativeButton("取消", null)
                .setPositiveButton("启动") { _, _ -> handle {
                    val localPort = local.text.toString().toIntOrNull() ?: error("本地端口无效。")
                    Native.forward(session.id, localPort, host.text.toString(), port.text.toString(), true)
                } }.show()
        }
    }

    private fun renderFiles(session: Session) {
        filePath.setText(session.path)
        fileAdapter.clear()
        fileAdapter.addAll(session.entries.map(::displayEntry))
    }

    private fun displayEntry(entry: JSONObject): String {
        val type = when (entry.getString("kind")) { "directory" -> "目录"; "file" -> "文件"; "symlink" -> "链接"; else -> "未知" }
        val size = if (entry.isNull("size")) "" else " · ${entry.getLong("size")} B"
        return "$type    ${entry.getString("name")}$size"
    }

    private fun child(session: Session, name: String): String {
        require(name.isNotEmpty() && name !in listOf(".", "..") && '/' !in name && name.none { it.isISOControl() }) { "远端文件名无效。" }
        return "${session.path.trimEnd('/')}/$name"
    }

    private fun showEntry(session: Session, entry: JSONObject) = handle {
        if (session.busy || !entry.getBoolean("readable_name")) return@handle
        val name = entry.getString("name")
        val path = child(session, name)
        when (entry.getString("kind")) {
            "directory" -> submitFile(session, 0, path)
            "file" -> {
                pickerSession = session
                pickerRemote = path
                startActivityForResult(Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, name), 43)
            }
        }
    }

    private fun submitFile(session: Session, action: Int, first: String, second: String = "") {
        if (!session.ready || session.busy) return
        check(Native.files(session.id, action, first, second)) { "文件操作队列繁忙。" }
        session.busy = true
        session.error = false
        session.status = "正在处理远端文件"
        if (action == 0) {
            session.path = first
            session.entries.clear()
            if (session === current) renderFiles(session)
        }
        render()
    }

    private fun fileFinished(session: Session, event: JSONObject) {
        session.status = event.getString("message")
        session.error = event.getBoolean("failed")
        session.busy = false
        val stage = session.staged
        val destination = session.destination
        if (!session.error && stage != null && destination != null) {
            session.staged = null
            session.destination = null
            session.busy = true
            session.status = "正在保存本地文件"
            Thread {
                val result = runCatching {
                    checkNotNull(contentResolver.openOutputStream(destination, "w")).use { output ->
                        stage.inputStream().use { it.copyTo(output) }
                    }
                }
                stage.delete()
                handler.post {
                    session.busy = false
                    session.error = result.isFailure
                    session.status = if (result.isSuccess) "下载完成" else "无法写入选中的文件"
                    if (!isDestroyed) render()
                }
            }.start()
        } else releaseFile(session)
    }

    private fun releaseFile(session: Session) {
        session.staged?.delete()
        session.staged = null
        session.destination = null
    }

    @Suppress("DEPRECATION")
    private fun pickUpload() {
        val session = current?.takeIf { it.ready && !it.busy } ?: return
        fun openPicker() {
            pickerSession = session
            pickerRemote = null
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), 42)
        }
        if (session.mode == 1) openPicker()
        else AlertDialog.Builder(this).setTitle("确认远端目标").setMessage("FTP 服务端可能替换同名文件。")
            .setNegativeButton("取消", null).setPositiveButton("选择文件") { _, _ -> openPicker() }.show()
    }

    private fun stageUpload(session: Session, uri: Uri) {
        session.busy = true
        session.status = "正在读取本地文件"
        render()
        Thread {
            var temporary: File? = null
            val result = runCatching {
                val stage = File.createTempFile("upload-", ".part", cacheDir).also { temporary = it }
                val displayName = contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                    if (it.moveToFirst()) it.getString(0) else null
                } ?: error("无法读取本地文件名。")
                checkNotNull(contentResolver.openInputStream(uri)).use { input -> stage.outputStream().use { input.copyTo(it) } }
                stage to displayName
            }
            handler.post {
                session.busy = false
                if (!session.live || isDestroyed || result.isFailure) {
                    temporary?.delete()
                    session.status = "无法读取选中的本地文件"
                    session.error = true
                } else handle {
                    val (stage, displayName) = result.getOrThrow()
                    try { submitFile(session, 3, child(session, displayName), stage.absolutePath); session.staged = stage }
                    catch (error: Exception) { stage.delete(); throw error }
                }
                if (!isDestroyed) render()
            }
        }.start()
    }

    private fun sendLine() { if (send((input.text.toString() + "\r").toByteArray())) input.text.clear() }

    private fun send(bytes: ByteArray): Boolean {
        val session = current?.takeIf { it.ready } ?: return false
        val sent = Native.input(session.id, bytes)
        if (!sent) status.text = "远端输入队列繁忙，请重试"
        return sent
    }

    private fun disconnect() {
        current?.let {
            if (it.live) Native.close(it.id)
            it.live = false
            it.ready = false
            it.status = "已断开"
            it.forwardPort = null
            releaseFile(it)
        }
        input.text.clear()
        render()
    }

    private fun render() {
        val session = current
        val isFiles = session?.mode?.let { it != 0 } == true
        files.visibility = if (isFiles) View.VISIBLE else View.GONE
        forwardAction.isEnabled = !isFiles && session?.ready == true
        forwardAction.text = if (session?.forwardPort != null) "停止转发" else "转发"
        terminalScroll.visibility = if (isFiles) View.GONE else View.VISIBLE
        for (view in listOf(input, sendAction, interruptAction)) view.visibility = if (isFiles) View.GONE else View.VISIBLE
        fileControls.forEach { it.isEnabled = isFiles && session?.ready == true && !session.busy }
        if (session != null) {
            if (status.text.toString() != session.status) status.text = session.status
            status.setTextColor(color(if (session.error) R.color.error else R.color.on_surface))
            if (terminal.text.toString() != session.content) {
                val atEnd = !terminalScroll.canScrollVertically(1)
                val scroll = terminalScroll.scrollY
                terminal.text = session.content
                terminalScroll.post { if (atEnd) terminalScroll.scrollTo(0, terminal.height) else terminalScroll.scrollTo(0, scroll) }
            }
        }
        input.isEnabled = session?.ready == true
        sendAction.isEnabled = input.isEnabled
        interruptAction.isEnabled = input.isEnabled
        stopAction.isEnabled = session?.live == true
    }

    @Suppress("DEPRECATION")
    private fun pickKey() {
        startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), 41)
    }

    @Deprecated("Uses the native document result on API 29 and later")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        super.onActivityResult(request, result, data)
        if (request == 41 && result == RESULT_OK) {
            keyUri = data?.data
            keyAction.text = if (keyUri == null) "选择私钥" else "已选择私钥"
        }
        if (request !in 42..43) return
        val session = pickerSession
        val path = pickerRemote
        pickerSession = null
        pickerRemote = null
        val uri = data?.data
        if (result != RESULT_OK || session?.ready != true || session.busy || uri == null) return
        if (request == 42) { stageUpload(session, uri); return }
        handle {
            val stage = File.createTempFile("download-", ".part", cacheDir)
            check(stage.delete()) { "无法准备下载临时文件。" }
            submitFile(session, 2, checkNotNull(path), stage.absolutePath)
            session.staged = stage
            session.destination = uri
        }
    }

    private fun clearKey() { keyUri = null; keyAction.text = "选择私钥" }

    private fun readKey(uri: Uri): ByteArray = contentResolver.openInputStream(uri)?.use { stream ->
        val buffer = java.io.ByteArrayOutputStream()
        val chunk = ByteArray(8192)
        while (buffer.size() <= 1024 * 1024) {
            val count = stream.read(chunk)
            if (count < 0) break
            buffer.write(chunk, 0, count)
        }
        val bytes = buffer.toByteArray()
        if (bytes.size > 1024 * 1024) { bytes.fill(0); error("私钥文件大于 1 MiB。") }
        require(bytes.isNotEmpty()) { "私钥文件为空。" }
        bytes
    } ?: error("无法读取私钥文件。")

    private inline fun handle(action: () -> Unit) {
        try { action() } catch (error: Exception) {
            AlertDialog.Builder(this).setTitle("无法完成操作").setMessage(error.message ?: "请重试")
                .setPositiveButton("关闭", null).show()
        } catch (_: LinkageError) {
            AlertDialog.Builder(this).setTitle("SSH 运行库不可用").setMessage("请使用包含对应 ABI 本机库的安装包。")
                .setPositiveButton("关闭", null).show()
        }
    }

    private fun color(id: Int) = getColor(id)
    private fun dp(value: Int) = (value * resources.displayMetrics.density + .5f).toInt()
    private fun column() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    private fun row() = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
    private fun weight() = LinearLayout.LayoutParams(0, -2, 1f)
    private fun spaced() = LinearLayout.LayoutParams(-1, dp(48)).apply { topMargin = dp(8) }
    private fun label(content: String, size: Float) = TextView(this).apply { text = content; textSize = size; setTextColor(color(R.color.on_surface)) }

    private fun shape(fill: Int, radius: Int, stroke: Int? = null) = GradientDrawable().apply {
        setColor(color(fill)); cornerRadius = dp(radius).toFloat()
        if (stroke != null) setStroke(dp(1), color(stroke))
    }

    private fun edit(label: String, type: Int, length: Int) = EditText(this).apply {
        hint = label
        contentDescription = label
        isSingleLine = true
        inputType = type
        filters = arrayOf(InputFilter.LengthFilter(length))
        minimumHeight = dp(48)
        setPadding(dp(12), 0, dp(12), 0)
        textSize = 14f
        setTextColor(color(R.color.on_surface))
        setHintTextColor(color(R.color.on_surface_variant))
        background = shape(R.color.surface, 8, R.color.outline)
        setOnFocusChangeListener { _, focused -> background = shape(R.color.surface, 8, if (focused) R.color.primary else R.color.outline) }
    }

    private fun button(label: String, primary: Boolean = false, action: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        minHeight = dp(48)
        minWidth = dp(48)
        textSize = 13f
        setPadding(dp(8), 0, dp(8), 0)
        val enabledText = color(if (primary) R.color.on_primary else R.color.primary)
        setTextColor(ColorStateList(arrayOf(intArrayOf(-android.R.attr.state_enabled), intArrayOf()), intArrayOf(color(R.color.on_surface_variant), enabledText)))
        val fill = if (primary) R.color.primary else R.color.surface
        val states = android.graphics.drawable.StateListDrawable().apply {
            addState(intArrayOf(-android.R.attr.state_enabled), shape(R.color.surface_container, 24))
            addState(intArrayOf(), shape(fill, 24, if (primary) null else R.color.outline))
        }
        background = RippleDrawable(ColorStateList.valueOf(0x30415f91), states, null)
        setOnClickListener { action() }
    }
}
