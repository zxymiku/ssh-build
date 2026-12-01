package org.sshbuild.client

object Native {
    init { System.loadLibrary("ssh_build_android") }
    @JvmStatic external fun open(location: String, host: String, port: String, user: String, secret: ByteArray, key: ByteArray, columns: Int, rows: Int, mode: Int, ca: String): Long
    @JvmStatic external fun poll(id: Long): String?
    @JvmStatic external fun transcript(id: Long): String?
    @JvmStatic external fun input(id: Long, bytes: ByteArray): Boolean
    @JvmStatic external fun resize(id: Long, columns: Int, rows: Int)
    @JvmStatic external fun forward(id: Long, localPort: Int, host: String, port: String, start: Boolean)
    @JvmStatic external fun close(id: Long)
    @JvmStatic external fun trust(id: Long, location: String, endpoint: String, fingerprint: String, accepted: Boolean)
    @JvmStatic external fun profiles(location: String): String
    @JvmStatic external fun saveProfile(location: String, host: String, port: String, user: String, mode: Int, remove: Boolean)
    @JvmStatic external fun files(id: Long, action: Int, first: String, second: String): Boolean
}
