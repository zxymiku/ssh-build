package org.sshbuild.client

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.Button
import android.widget.ArrayAdapter
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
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
    private enum class Page { CONNECTIONS, EDITOR, SESSIONS }

    private data class SavedConnection(val host: String, val port: Int, val username: String, val protocol: Int)

    private var page = Page.CONNECTIONS
    private var renderedSession: Long? = null
    private var editing: SavedConnection? = null
    private lateinit var root: LinearLayout
    private lateinit var navigation: LinearLayout
    private lateinit var connectionsTab: Button
    private lateinit var sessionsTab: Button
    private lateinit var connectionsPage: ScrollView
    private lateinit var form: ScrollView
    private lateinit var sessionsPage: FrameLayout
    private lateinit var savedRows: LinearLayout
    private lateinit var deleteProfileAction: Button
    private lateinit var protocolAction: Button
    private lateinit var host: EditText
    private lateinit var port: EditText
    private lateinit var user: EditText
    private lateinit var secret: EditText
    private lateinit var keyControls: View
    private lateinit var keyAction: Button
    private lateinit var clearKeyAction: Button
    private lateinit var emptySession: View
    private lateinit var sessionWorkspace: LinearLayout
    private lateinit var sessionPicker: Button
    private lateinit var sessionTitle: TextView
    private lateinit var sessionProtocol: TextView
    private lateinit var status: TextView
    private lateinit var terminalPane: LinearLayout
    private lateinit var terminalScroll: ScrollView
    private lateinit var terminal: TextView
    private lateinit var input: EditText
    private lateinit var sendAction: Button
    private lateinit var interruptAction: Button
    private lateinit var stopAction: Button
    private lateinit var forwardAction: Button
    private lateinit var files: LinearLayout
    private lateinit var filePath: EditText
    private lateinit var emptyFiles: TextView
    private lateinit var fileAdapter: ArrayAdapter<JSONObject>
    private lateinit var fileControls: List<View>

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        location = noBackupFilesDir.resolve("settings.json").absolutePath
        root = column().apply {
            setBackgroundColor(color(R.color.surface))
            isFocusableInTouchMode = true
        }
        root.setOnApplyWindowInsetsListener { view, insets ->
            if (android.os.Build.VERSION.SDK_INT >= 30) {
                val system = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                val ime = insets.getInsets(WindowInsets.Type.ime())
                view.setPadding(system.left, system.top, system.right, maxOf(system.bottom, ime.bottom))
            } else {
                @Suppress("DEPRECATION")
                view.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
            }
            insets
        }
        @Suppress("DEPRECATION")
        if (android.os.Build.VERSION.SDK_INT < 35) window.decorView.systemUiVisibility =
            View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION

        val header = row().apply { setPadding(dp(20), dp(12), dp(20), dp(12)) }
        header.addView(mark(">_").apply { importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO },
            LinearLayout.LayoutParams(dp(42), dp(42)))
        header.addView(label("SSH Build", 23f, strong = true), LinearLayout.LayoutParams(-2, -2).apply {
            marginStart = dp(12)
        })
        root.addView(header)

        navigation = row().apply {
            setPadding(dp(4), dp(4), dp(4), dp(4))
            background = shape(R.color.surface_container, 26)
        }
        connectionsTab = button("连接") { navigate(Page.CONNECTIONS) }
        sessionsTab = button("会话") { navigate(Page.SESSIONS) }
        navigation.addView(connectionsTab, weight())
        navigation.addView(sessionsTab, weight(6))
        root.addView(navigation, below(4).apply {
            marginStart = dp(20)
            marginEnd = dp(20)
            bottomMargin = dp(14)
        })

        connectionsPage = connectionsView()
        form = editorView()
        sessionsPage = sessionsView()
        val body = FrameLayout(this)
        for (pageView in listOf(connectionsPage, form, sessionsPage)) {
            body.addView(pageView, FrameLayout.LayoutParams(-1, -1, Gravity.TOP or Gravity.CENTER_HORIZONTAL))
        }
        body.addOnLayoutChangeListener { _, left, _, right, _, oldLeft, _, oldRight, _ ->
            val availableWidth = right - left
            if (availableWidth != oldRight - oldLeft && availableWidth > 0) {
                for (pageView in listOf(connectionsPage, form, sessionsPage)) {
                    val maximum = if (pageView === sessionsPage) dp(1100) else dp(660)
                    pageView.layoutParams = (pageView.layoutParams as FrameLayout.LayoutParams).apply {
                        this.width = minOf(availableWidth, maximum)
                    }
                }
            }
        }
        root.addView(body, LinearLayout.LayoutParams(-1, 0, 1f))
        setContentView(root)
        refreshProfiles()
        navigate(Page.CONNECTIONS)
    }

    private fun connectionsView(): ScrollView {
        val content = column().apply { setPadding(dp(20), 0, dp(20), dp(24)) }
        val card = column().apply {
            background = shape(R.color.surface_feature, 22, R.color.divider)
            setPadding(dp(20), dp(20), dp(20), dp(18))
        }
        card.addView(label("连接到服务器", 28f, strong = true))
        card.addView(label("SSH  ·  SFTP  ·  FTP  ·  FTPS", 14f, R.color.on_surface_variant), below(8))
        card.addView(button("＋ 新建连接", true) { openEditor() }, below(22))
        content.addView(card)
        content.addView(label("已保存连接", 20f, strong = true), below(26))
        savedRows = column()
        content.addView(savedRows, below(12))
        return scroll(content)
    }

    private fun editorView(): ScrollView {
        val content = column().apply { setPadding(dp(20), dp(8), dp(20), dp(24)) }
        val bar = row()
        bar.addView(button("‹ 返回") { navigate(Page.CONNECTIONS) })
        bar.addView(label("连接设置", 23f, strong = true), weight(12))
        content.addView(bar)

        val fields = column().apply {
            background = shape(R.color.surface_container, 20, R.color.divider)
            setPadding(dp(16), dp(16), dp(16), dp(16))
        }
        protocolAction = button("SSH  ▾") {
            AlertDialog.Builder(this).setTitle("连接协议").setSingleChoiceItems(protocols, mode) { dialog, selected ->
                setProtocol(selected, true)
                dialog.dismiss()
            }.setNegativeButton("取消", null).show()
        }.apply { gravity = Gravity.CENTER_VERTICAL or Gravity.START }
        fields.addView(labeled("协议", protocolAction))

        host = edit("服务器地址", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI, 253)
        port = edit("端口", InputType.TYPE_CLASS_NUMBER, 5).apply { setText("22") }
        val address = row().apply { gravity = Gravity.TOP }
        address.addView(labeled("主机或 IP", host), weight())
        address.addView(labeled("端口", port), LinearLayout.LayoutParams(dp(84), -2).apply { marginStart = dp(12) })
        fields.addView(address, below(14))

        user = edit("账号", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 255)
        secret = edit("当前连接的密码", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD, 2048).apply {
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            isSaveEnabled = false
        }
        fields.addView(labeled("用户名", user), below(14))
        fields.addView(labeled("密码或密钥口令", secret), below(14))

        val keys = row()
        keyAction = button("选择私钥") { pickKey() }.apply { gravity = Gravity.CENTER_VERTICAL or Gravity.START }
        clearKeyAction = button("清除") { clearKey() }.apply { visibility = View.GONE }
        keys.addView(keyAction, weight())
        keys.addView(clearKeyAction, LinearLayout.LayoutParams(-2, -2).apply { marginStart = dp(8) })
        keyControls = labeled("SSH 私钥 · 可选", keys)
        fields.addView(keyControls, below(14))
        content.addView(fields, below(14))

        val actions = row()
        actions.addView(button("保存配置") { saveProfile() }, weight())
        actions.addView(button("连接", true, ::connect), weight(10))
        content.addView(actions, below(16))
        deleteProfileAction = button("删除已保存的连接", action = ::removeProfile)
        content.addView(deleteProfileAction, below(12))
        return scroll(content)
    }

    private fun sessionsView(): FrameLayout = FrameLayout(this).apply {
        setPadding(dp(16), 0, dp(16), dp(10))
        emptySession = column().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            background = shape(R.color.surface_container, 22, R.color.divider)
            setPadding(dp(20), dp(28), dp(20), dp(22))
            addView(mark(">_").apply { importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO },
                LinearLayout.LayoutParams(dp(52), dp(52)))
            addView(label("暂无会话", 23f, strong = true), centeredBelow(14))
            addView(button("新建连接", true) { openEditor() }, centeredBelow(18))
        }
        addView(emptySession, FrameLayout.LayoutParams(-1, -2, Gravity.TOP))
        sessionWorkspace = column()
        sessionWorkspace.addView(sessionHeader())
        terminalPane = terminalView()
        sessionWorkspace.addView(terminalPane, LinearLayout.LayoutParams(-1, 0, 1f).apply { topMargin = dp(10) })
        files = fileView()
        sessionWorkspace.addView(files, LinearLayout.LayoutParams(-1, 0, 1f).apply { topMargin = dp(10) })
        addView(sessionWorkspace, FrameLayout.LayoutParams(-1, -1))
    }

    private fun sessionHeader(): View {
        val header = column().apply {
            background = shape(R.color.surface_container, 18, R.color.divider)
            setPadding(dp(14), dp(11), dp(14), dp(6))
        }
        val title = row()
        sessionProtocol = pill("")
        sessionTitle = label("", 17f, strong = true).apply { singleLine(TextUtils.TruncateAt.MIDDLE) }
        title.addView(sessionProtocol)
        title.addView(sessionTitle, weight(10))
        header.addView(title)
        status = label("", 13f, R.color.on_surface_variant).apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        header.addView(status, below(5))

        val actions = row()
        sessionPicker = button("切换会话", action = ::showSessions)
        forwardAction = button("端口转发", action = ::showForward)
        stopAction = button("断开", action = ::disconnect)
        for (action in listOf(sessionPicker, forwardAction, stopAction)) {
            actions.addView(action, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(6) })
        }
        header.addView(actions, below(6))
        return header
    }

    private fun terminalView(): LinearLayout = column().apply {
        val panel = column().apply {
            background = shape(R.color.terminal, 18, R.color.divider)
            clipToOutline = true
        }
        val header = row().apply {
            setBackgroundColor(color(R.color.surface_container))
            setPadding(dp(14), 0, dp(6), 0)
        }
        header.addView(label("终端", 14f, strong = true), weight())
        interruptAction = button("Ctrl+C") { send(byteArrayOf(3)) }
        header.addView(interruptAction)
        panel.addView(header)

        terminal = label("", 14f, R.color.on_terminal).apply {
            typeface = Typeface.MONOSPACE
            setTextIsSelectable(true)
            setLineSpacing(dp(3).toFloat(), 1f)
            setPadding(dp(14), dp(14), dp(14), dp(14))
        }
        terminalScroll = scroll(terminal).apply {
            isFillViewport = true
            addOnLayoutChangeListener { view, l, t, r, b, oldL, oldT, oldR, oldB ->
                if (view.width > 0 && view.height > 0 && (r - l != oldR - oldL || b - t != oldB - oldT)) {
                    terminalSize = ((view.width - dp(28)) / terminal.paint.measureText("M")).toInt().coerceAtLeast(1) to
                        ((view.height - dp(28)) / terminal.lineHeight).coerceAtLeast(1)
                    resizeCurrent()
                }
            }
        }
        panel.addView(terminalScroll, LinearLayout.LayoutParams(-1, 0, 1f))
        addView(panel, LinearLayout.LayoutParams(-1, 0, 1f))

        val composer = row()
        input = edit("输入命令", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 16000).apply {
            typeface = Typeface.MONOSPACE
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            isSaveEnabled = false
            imeOptions = EditorInfo.IME_ACTION_SEND
            setOnEditorActionListener { _, action, _ ->
                if (action == EditorInfo.IME_ACTION_SEND) { sendLine(); true } else false
            }
        }
        sendAction = button("发送", true, ::sendLine)
        composer.addView(input, weight())
        composer.addView(sendAction, LinearLayout.LayoutParams(-2, -2).apply { marginStart = dp(8) })
        addView(composer, below(10))
    }

    private fun fileView(): LinearLayout = column().apply {
        val pathRow = row()
        filePath = edit("远端路径", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 4096).apply {
            typeface = Typeface.MONOSPACE
        }
        pathRow.addView(filePath, weight())
        val openPath = button("打开路径") { current?.let { submitFile(it, 0, filePath.text.toString()) } }
        pathRow.addView(openPath, LinearLayout.LayoutParams(-2, -2).apply { marginStart = dp(8) })
        addView(pathRow)

        val listFrame = FrameLayout(this@MainActivity).apply {
            background = shape(R.color.surface_container, 18, R.color.divider)
            clipToOutline = true
        }
        fileAdapter = object : ArrayAdapter<JSONObject>(this@MainActivity, android.R.layout.simple_list_item_1, mutableListOf()) {
            override fun getView(position: Int, convertView: View?, parent: android.view.ViewGroup): View =
                ((convertView as? FileRow) ?: FileRow()).apply { bind(checkNotNull(getItem(position))) }
        }
        val fileRows = ListView(this@MainActivity).apply {
            adapter = fileAdapter
            divider = android.graphics.drawable.ColorDrawable(color(R.color.divider))
            dividerHeight = dp(1)
            setOnItemClickListener { _, _, index, _ ->
                current?.let { session -> session.entries.getOrNull(index)?.let { showEntry(session, it) } }
            }
        }
        listFrame.addView(fileRows, FrameLayout.LayoutParams(-1, -1))
        emptyFiles = label("", 14f, R.color.on_surface_variant).apply {
            setPadding(dp(16), dp(16), dp(16), dp(16))
            gravity = Gravity.CENTER
        }
        listFrame.addView(emptyFiles, FrameLayout.LayoutParams(-1, -2, Gravity.CENTER))
        addView(listFrame, LinearLayout.LayoutParams(-1, 0, 1f).apply { topMargin = dp(10) })

        val toolbar = row()
        val newFolder = button("新建目录") {
            val session = current ?: return@button
            val name = edit("目录名称", InputType.TYPE_CLASS_TEXT, 255)
            val container = column().apply { setPadding(dp(22), dp(12), dp(22), dp(2)); addView(name) }
            AlertDialog.Builder(this@MainActivity).setTitle("新建远端目录").setView(container).setNegativeButton("取消", null)
                .setPositiveButton("新建") { _, _ -> handle { submitFile(session, 1, child(session, name.text.toString())) } }.show()
        }
        val upload = button("上传文件", true, ::pickUpload)
        toolbar.addView(newFolder, weight())
        toolbar.addView(upload, weight(8))
        addView(toolbar, below(10))
        fileControls = listOf(filePath, fileRows, openPath, newFolder, upload)
    }

    private inner class FileRow : LinearLayout(this@MainActivity) {
        private val title = label("", 15f, strong = true).apply { singleLine(TextUtils.TruncateAt.MIDDLE) }
        private val details = label("", 12f, R.color.on_surface_variant)

        init {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(14), dp(11), dp(14), dp(11))
            minimumHeight = dp(58)
            addView(title)
            addView(details, below(3))
        }

        fun bind(entry: JSONObject) {
            title.text = entry.getString("name")
            val kind = when (entry.getString("kind")) {
                "directory" -> "目录"
                "file" -> "文件"
                "symlink" -> "链接"
                else -> "未知类型"
            }
            details.text = if (entry.isNull("size")) kind else "$kind  ·  ${entry.getLong("size")} B"
        }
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
                var needsRender = false
                monitor@ for (session in sessions) {
                    if (!session.live) continue
                    var changed = false
                    for (index in 0 until 8) {
                        val event = Native.poll(session.id)?.let(::JSONObject) ?: break
                        needsRender = needsRender || session === current
                        when (event.getString("type")) {
                            "trust" -> { confirmTrust(session, event); break@monitor }
                            "connected" -> {
                                session.status = "已连接"
                                session.ready = true
                                if (session === current) resizeCurrent()
                            }
                            "output" -> changed = true
                            "files_ready" -> { session.ready = true; submitFile(session, 0, ".") }
                            "directory" -> {
                                val items = event.getJSONArray("entries")
                                for (i in 0 until items.length()) {
                                    if (session.entries.size >= 50_000) break
                                    val item = items.getJSONObject(i)
                                    session.entries.add(item)
                                    if (session === current) fileAdapter.add(item)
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
                if (needsRender) render()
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
        protocolAction.text = "${protocols[mode]}  ▾"
        keyControls.visibility = if (value < 2) View.VISIBLE else View.GONE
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
        val session = Session(id, "${protocols[mode]} · ${user.text}@${endpoint(host.text.toString(), port.text.toString())}", mode)
        sessions.add(session)
        current = session
        input.text.clear()
        renderFiles(session)
        navigate(Page.SESSIONS)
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

    private fun openEditor(profile: SavedConnection? = null) {
        editing = profile
        host.setText(profile?.host.orEmpty())
        port.setText(profile?.port?.toString() ?: "22")
        user.setText(profile?.username.orEmpty())
        secret.text.clear()
        clearKey()
        setProtocol(profile?.protocol ?: 0, false)
        deleteProfileAction.visibility = if (profile == null) View.GONE else View.VISIBLE
        form.scrollTo(0, 0)
        navigate(Page.EDITOR)
    }

    private fun saveProfile() = handle {
        val address = host.text.toString().trim()
        val service = port.text.toString().trim()
        val username = user.text.toString().trim()
        Native.saveProfile(location, address, service, username, mode, false)
        editing = SavedConnection(address, service.toInt(), username, mode)
        deleteProfileAction.visibility = View.VISIBLE
        refreshProfiles()
        Toast.makeText(this, "连接配置已保存", Toast.LENGTH_SHORT).show()
    }

    private fun removeProfile() {
        val profile = editing ?: return
        AlertDialog.Builder(this).setTitle("删除已保存的连接？")
            .setMessage("${profile.username}@${endpoint(profile.host, profile.port.toString())}")
            .setNegativeButton("取消", null)
            .setPositiveButton("删除") { _, _ -> handle {
                Native.saveProfile(location, profile.host, profile.port.toString(), profile.username, profile.protocol, true)
                editing = null
                refreshProfiles()
                navigate(Page.CONNECTIONS)
            } }.show()
    }

    private fun refreshProfiles() {
        savedRows.removeAllViews()
        val profiles = try {
            JSONArray(Native.profiles(location))
        } catch (_: Exception) {
            savedMessage("无法读取已保存的连接")
            return
        } catch (_: LinkageError) {
            savedMessage("连接库不可用")
            return
        }
        if (profiles.length() == 0) {
            savedMessage("暂无已保存的连接")
            return
        }
        for (index in 0 until profiles.length()) {
            val entry = profiles.getJSONObject(index)
            val profile = SavedConnection(
                entry.getString("host"), entry.getInt("port"), entry.getString("user"),
                profileModes.indexOf(entry.optString("mode")).coerceAtLeast(0)
            )
            val item = row().apply {
                minimumHeight = dp(70)
                background = ripple(shape(R.color.surface_container, 16, R.color.divider))
                setPadding(dp(12), dp(12), dp(12), dp(12))
                isFocusable = true
                setOnClickListener { openEditor(profile) }
            }
            item.addView(mark(if (profile.protocol == 0) ">_" else "↕").apply {
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            }, LinearLayout.LayoutParams(dp(40), dp(40)))
            val summary = column()
            summary.addView(label(profile.host, 16f, strong = true).apply { singleLine(TextUtils.TruncateAt.MIDDLE) })
            summary.addView(label("${profile.username}  ·  端口 ${profile.port}", 13f, R.color.on_surface_variant).apply {
                singleLine(TextUtils.TruncateAt.END)
            }, below(3))
            item.addView(summary, weight(12))
            item.addView(pill(protocols[profile.protocol]), LinearLayout.LayoutParams(-2, -2).apply { marginStart = dp(8) })
            savedRows.addView(item, below(if (index == 0) 0 else 8))
        }
    }

    private fun savedMessage(message: String) {
        savedRows.addView(label(message, 14f, R.color.on_surface_variant).apply {
            background = shape(R.color.surface_container, 16, R.color.divider)
            setPadding(dp(16), dp(17), dp(16), dp(17))
        })
    }

    private fun endpoint(address: String, service: String): String =
        if (':' in address && !address.startsWith('[')) "[$address]:$service" else "$address:$service"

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

    private fun navigate(destination: Page) {
        currentFocus?.let { focus ->
            getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(focus.windowToken, 0)
        }
        root.requestFocus()
        if (page == Page.EDITOR && destination != Page.EDITOR) {
            secret.text.clear()
            clearKey()
        }
        page = destination
        navigation.visibility = if (page == Page.EDITOR) View.GONE else View.VISIBLE
        connectionsTab.isSelected = page == Page.CONNECTIONS
        sessionsTab.isSelected = page == Page.SESSIONS
        connectionsPage.visibility = if (page == Page.CONNECTIONS) View.VISIBLE else View.GONE
        form.visibility = if (page == Page.EDITOR) View.VISIBLE else View.GONE
        sessionsPage.visibility = if (page == Page.SESSIONS) View.VISIBLE else View.GONE
        render()
    }

    @Deprecated("Handles back navigation on supported versions of Android")
    override fun onBackPressed() {
        if (page == Page.CONNECTIONS) super.onBackPressed() else navigate(Page.CONNECTIONS)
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
        fileAdapter.setNotifyOnChange(false)
        fileAdapter.clear()
        fileAdapter.addAll(session.entries)
        fileAdapter.notifyDataSetChanged()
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
        if (!sent) Toast.makeText(this, "远端输入队列繁忙，请重试", Toast.LENGTH_SHORT).show()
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
        val sessionTab = if (sessions.isEmpty()) "会话" else "会话  ${sessions.size}"
        if (sessionsTab.text != sessionTab) sessionsTab.text = sessionTab
        if (page != Page.SESSIONS) return

        emptySession.visibility = if (session == null) View.VISIBLE else View.GONE
        sessionWorkspace.visibility = if (session != null) View.VISIBLE else View.GONE
        if (session == null) return

        val fileMode = session.mode != 0
        val protocol = protocols[session.mode]
        val title = session.label.substringAfter(" · ")
        if (sessionTitle.text != title) sessionTitle.text = title
        if (sessionProtocol.text != protocol) sessionProtocol.text = protocol
        if (status.text != session.status) status.text = session.status
        status.setTextColor(color(when {
            session.error -> R.color.error
            session.ready -> R.color.success
            else -> R.color.on_surface_variant
        }))

        sessionPicker.visibility = if (sessions.size > 1) View.VISIBLE else View.GONE
        forwardAction.visibility = if (!fileMode && session.ready) View.VISIBLE else View.GONE
        val forwardLabel = if (session.forwardPort != null) "停止转发" else "端口转发"
        if (forwardAction.text != forwardLabel) forwardAction.text = forwardLabel
        stopAction.visibility = if (session.live) View.VISIBLE else View.GONE
        terminalPane.visibility = if (fileMode) View.GONE else View.VISIBLE
        files.visibility = if (fileMode) View.VISIBLE else View.GONE

        if (fileMode) {
            val placeholder = when {
                session.busy -> "正在读取目录…"
                !session.ready -> session.status
                else -> "此目录为空"
            }
            emptyFiles.visibility = if (session.entries.isEmpty()) View.VISIBLE else View.GONE
            if (emptyFiles.text != placeholder) emptyFiles.text = placeholder
            fileControls.forEach { it.isEnabled = session.ready && !session.busy }
        } else {
            val output = session.content.ifEmpty {
                if (session.ready) "正在等待远端输出…" else session.status
            }
            val changedSession = renderedSession != session.id
            if (changedSession || !TextUtils.equals(terminal.text, output)) {
                val atEnd = changedSession || !terminalScroll.canScrollVertically(1)
                val offset = terminalScroll.scrollY
                terminal.text = output
                terminalScroll.post { terminalScroll.scrollTo(0, if (atEnd) terminal.height else offset) }
            }
            input.isEnabled = session.ready
            sendAction.isEnabled = session.ready
            interruptAction.isEnabled = session.ready
        }
        renderedSession = session.id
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
            clearKeyAction.visibility = if (keyUri == null) View.GONE else View.VISIBLE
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

    private fun clearKey() {
        keyUri = null
        keyAction.text = "选择私钥"
        clearKeyAction.visibility = View.GONE
    }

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

}
