"""Loopback-only SSH interoperability fixture. Requires Python cryptography."""

import hmac
import hashlib
import os
import secrets
import socketserver
import struct
import sys
from pathlib import Path

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding, rsa
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

# RFC 3526 group 14, used with SHA-256 as specified in RFC 8268.
GROUP14 = int(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD1"
    "29024E088A67CC74020BBEA63B139B22514A08798E3404DD"
    "EF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245"
    "E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED"
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3D"
    "C2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F"
    "83655D23DCA3AD961C62F356208552BB9ED529077096966D"
    "670C354E4ABC9804F1746C08CA18217C32905E462E36CE3B"
    "E39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9"
    "DE2BCBF6955817183995497CEA956AE515D2261898FA0510"
    "15728E5A8AACAA68FFFFFFFFFFFFFFFF", 16
)


def u32(number):
    return struct.pack(">I", number)


def string(value):
    return u32(len(value)) + value


def mpint(number):
    return string(number.to_bytes((number.bit_length() + 8) // 8, "big"))


class Fields:
    def __init__(self, data):
        self.data = data

    def take(self, size):
        if size > len(self.data):
            raise ValueError("truncated field")
        part, self.data = self.data[:size], self.data[size:]
        return part

    def integer(self):
        return struct.unpack(">I", self.take(4))[0]

    def string(self):
        return self.take(self.integer())

    def offset(self):
        return struct.unpack(">Q", self.take(8))[0]


class Sftp:
    def __init__(self):
        self.pending = b""
        self.files = {b"hello.txt": bytearray(b"sftp fixture content\n")}
        self.directories = set()
        self.handles = {}

    @staticmethod
    def attrs(size, mode):
        return u32(5) + struct.pack(">Q", size) + u32(mode)

    def receive(self, payload):
        self.pending += payload
        while len(self.pending) >= 4:
            length = struct.unpack(">I", self.pending[:4])[0]
            if not 1 <= length <= 512 * 1024:
                raise ValueError("invalid SFTP fixture frame")
            if len(self.pending) < length + 4:
                break
            frame, self.pending = self.pending[4:length + 4], self.pending[length + 4:]
            result = self.reply(frame[0], Fields(frame[1:]))
            yield string(result)

    def reply(self, code, fields):
        if code == 1:
            return b"\x02" + u32(3)
        request = fields.take(4)

        def status(message):
            return b"\x65" + request + u32(message) + string(b"fixture") + string(b"")

        def handle(value):
            token = secrets.token_bytes(8)
            self.handles[token] = value
            return b"\x66" + request + string(token)

        if code == 3:
            name = fields.string().removeprefix(b"./")
            flags = fields.integer()
            if flags & 8:
                if flags & 32 and name in self.files:
                    return status(4)
                self.files.setdefault(name, bytearray())
            return handle(name) if name in self.files else status(2)
        if code == 4:
            self.handles.pop(fields.string(), None)
            return status(0)
        if code == 5:
            data = self.files[self.handles[fields.string()]]
            offset, length = fields.offset(), fields.integer()
            chunk = bytes(data[offset:offset + length])
            return b"\x67" + request + string(chunk) if chunk else status(1)
        if code == 6:
            data = self.files[self.handles[fields.string()]]
            offset, chunk = fields.offset(), fields.string()
            data[offset:offset + len(chunk)] = chunk
            return status(0)
        if code == 8:
            data = self.files[self.handles[fields.string()]]
            return b"\x69" + request + self.attrs(len(data), 0o100644)
        if code == 11:
            name = fields.string()
            if name not in (b".", b"/", b"./") and name.removeprefix(b"./") not in self.directories:
                return status(2)
            return handle([entry for entry in self.files] + [entry for entry in self.directories])
        if code == 12:
            entries = self.handles[fields.string()]
            if not entries:
                return status(1)
            result = b"\x68" + request + u32(len(entries))
            for name in entries:
                size, mode = (len(self.files[name]), 0o100644) if name in self.files else (0, 0o040755)
                result += string(name) + string(name) + self.attrs(size, mode)
            entries.clear()
            return result
        if code == 13:
            self.files.pop(fields.string().removeprefix(b"./"), None)
            return status(0)
        if code == 14:
            self.directories.add(fields.string().removeprefix(b"./"))
            return status(0)
        if code == 18:
            source = fields.string().removeprefix(b"./")
            target = fields.string().removeprefix(b"./")
            if target in self.files:
                return status(4)
            self.files[target] = self.files.pop(source)
            return status(0)
        return status(8)


class Peer:
    def __init__(self, reader, writer):
        self.reader = reader
        self.writer = writer
        self.tx = self.rx = 0
        self.encrypt = self.decrypt = None
        self.mac_send = self.mac_receive = b""

    def send(self, body):
        block = 16 if self.encrypt else 8
        pad = block - (len(body) + 5) % block
        if pad < 4:
            pad += block
        clear = u32(1 + len(body) + pad) + bytes([pad]) + body + secrets.token_bytes(pad)
        if self.encrypt:
            tag = hmac.digest(self.mac_send, u32(self.tx) + clear, "sha256")
            clear = self.encrypt.update(clear) + tag
        self.writer.write(clear)
        self.tx += 1

    def read(self):
        if self.decrypt:
            first = self.decrypt.update(self.exact(16))
        else:
            first = self.exact(4)
        length = struct.unpack(">I", first[:4])[0]
        if not 1 <= length <= 256 * 1024:
            raise ValueError("unreasonable SSH frame")
        rest = self.exact(length + 4 - len(first))
        clear = first + (self.decrypt.update(rest) if self.decrypt else rest)
        if self.decrypt:
            tag = hmac.digest(self.mac_receive, u32(self.rx) + clear, "sha256")
            if not hmac.compare_digest(tag, self.exact(32)):
                raise ValueError("incorrect packet MAC")
        self.rx += 1
        return clear[5:len(clear) - clear[4]]

    def exact(self, size):
        data = self.reader.read(size)
        if len(data) != size:
            raise EOFError
        return data

    def handshake(self, identity):
        server_id = b"SSH-2.0-ssh-build-fixture"
        self.writer.write(server_id + b"\r\n")
        client_id = self.reader.readline(256).rstrip(b"\r\n")
        if not client_id.startswith(b"SSH-2.0-"):
            raise EOFError
        client_kex = self.read()
        assert client_kex[0] == 20
        if os.environ.get("SSH_BUILD_TRACE_FIXTURE"):
            offered = Fields(client_kex[17:])
            print([offered.string().decode() for _ in range(10)], file=sys.stderr, flush=True)
        names = [b"diffie-hellman-group14-sha256", b"rsa-sha2-256", b"aes128-ctr", b"aes128-ctr",
                 b"hmac-sha2-256", b"hmac-sha2-256", b"none", b"none", b"", b""]
        server_kex = b"\x14" + secrets.token_bytes(16) + b"".join(map(string, names)) + bytes(5)
        self.send(server_kex)
        exchange = self.read()
        assert exchange[0] == 30
        client_public = int.from_bytes(Fields(exchange[1:]).string(), "big")
        assert 1 < client_public < GROUP14 - 1
        ephemeral = secrets.randbits(256) | (1 << 255)
        server_public = mpint(pow(2, ephemeral, GROUP14))
        shared = mpint(pow(client_public, ephemeral, GROUP14))
        pub = identity.public_key().public_numbers()
        host_key = string(b"ssh-rsa") + mpint(pub.e) + mpint(pub.n)
        values = [client_id, server_id, client_kex, server_kex, host_key]
        exchange_hash = hashlib.sha256(b"".join(map(string, values)) + mpint(client_public) + server_public + shared).digest()
        signature = identity.sign(exchange_hash, padding.PKCS1v15(), hashes.SHA256())
        self.send(b"\x1f" + string(host_key) + server_public + string(string(b"rsa-sha2-256") + string(signature)))
        self.send(b"\x15")
        assert self.read() == b"\x15"

        def key(letter, length):
            return hashlib.sha256(shared + exchange_hash + letter + exchange_hash).digest()[:length]

        self.decrypt = Cipher(algorithms.AES(key(b"C", 16)), modes.CTR(key(b"A", 16))).decryptor()
        self.encrypt = Cipher(algorithms.AES(key(b"D", 16)), modes.CTR(key(b"B", 16))).encryptor()
        self.mac_receive = key(b"E", 32)
        self.mac_send = key(b"F", 32)


class GuiTerminal:
    """Script the ANSI application used by the Windows interactive UI check."""

    def __init__(self):
        self.input = bytearray()
        self.fullscreen = False

    def receive(self, data):
        if self.fullscreen:
            self.input.extend(data)
            if self.input == b"\x1bOA":
                self.input.clear()
                return b"\x1b[5;5Harrow-up received"
            if self.input == b"\x03":
                self.input.clear()
                self.fullscreen = False
                return b"\x1b[?1l\x1b[?1049l\r\ninterrupt received\r\n"
            assert b"\x1bOA".startswith(self.input), self.input
            return b""

        self.input.extend(data)
        if self.input == b"z":
            self.input.clear()
            return b"key z received before Enter\r\n"
        if self.input in (b"pw\t", b"wh\t"):
            self.input.clear()
            return b"completion request reached the shell\r\n"
        if self.input == b"pwd":
            return b"favorite staged without Enter\r\n"
        if b"\r" not in self.input:
            return b""
        line, _, remainder = self.input.partition(b"\r")
        self.input = bytearray(remainder)
        if line == b"fullscreen":
            self.fullscreen = True
            return b"\x1b[?1049h\x1b[2J\x1b[4;5H\x1b[32mfullscreen fixture\x1b[0m\x1b[?1h"
        return b"echo: " + line + b"\r\n"


class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        self.connection.settimeout(40 if os.environ.get("SSH_BUILD_GUI_TERMINAL") == "1" else 10)
        peer = Peer(self.rfile, self.wfile)
        try:
            peer.handshake(self.server.identity)
            self.session(peer)
        except (EOFError, ConnectionError, TimeoutError):
            pass

    def session(self, peer):
        authenticated = False
        channel = None
        forward_channel = None
        sftp = None
        gui_terminal = GuiTerminal() if os.environ.get("SSH_BUILD_GUI_TERMINAL") == "1" else None
        while True:
            packet = peer.read()
            code, fields = packet[0], Fields(packet[1:])
            if code == 1:
                return
            if code == 5:
                peer.send(b"\x06" + string(fields.string()))
            elif code == 50:
                user, service, auth = fields.string(), fields.string(), fields.string()
                if auth == b"password":
                    self.server.password_attempts += 1
                    self.server.count_path.write_text(str(self.server.password_attempts), encoding="utf-8")
                authenticated = (
                    user == b"fixture" and service == b"ssh-connection" and auth == b"password"
                    and fields.take(1) == b"\x00" and fields.string() == b"local-fixture-only"
                )
                peer.send(b"\x34" if authenticated else b"\x33" + string(b"password") + b"\x00")
            elif code == 90 and authenticated:
                kind = fields.string()
                number = fields.integer()
                fields.integer()
                fields.integer()
                if kind == b"session":
                    channel, recipient = number, 0
                elif kind == b"direct-tcpip":
                    assert fields.string() == b"127.0.0.1" and fields.integer() == 9876
                    assert fields.string() == b"127.0.0.1"
                    forward_channel, recipient = number, 1
                else:
                    raise AssertionError("unsupported channel")
                peer.send(b"\x5b" + u32(number) + u32(recipient) + u32(2 * 1024 * 1024) + u32(32768))
            elif code == 98 and channel is not None:
                assert fields.integer() == 0
                request, response = fields.string(), fields.take(1)
                if request == b"subsystem" and fields.string() == b"sftp":
                    sftp = Sftp()
                if request == b"pty-req" and gui_terminal is not None:
                    assert fields.string() == b"xterm-256color"
                    assert fields.integer() > 1 and fields.integer() > 1
                if request == b"window-change":
                    columns, rows = fields.integer(), fields.integer()
                    if gui_terminal is None:
                        assert (columns, rows) == (101, 31)
                    else:
                        assert columns > 1 and rows > 1
                        self.data(peer, channel, f"\r\nviewport {columns}x{rows}\r\n".encode())
                if response == b"\x01":
                    supported = request in (b"pty-req", b"shell", b"window-change") or sftp is not None
                    peer.send((b"\x63" if supported else b"\x64") + u32(channel))
                if request == b"shell":
                    self.data(peer, channel, b"fixture shell\r\n")
            elif code == 94 and channel is not None:
                recipient = fields.integer()
                data = fields.string()
                if recipient == 1:
                    self.data(peer, forward_channel, data)
                elif sftp:
                    for frame in sftp.receive(data):
                        for start in range(0, len(frame), 16000):
                            self.data(peer, channel, frame[start:start + 16000])
                elif gui_terminal is not None:
                    response = gui_terminal.receive(data)
                    if response:
                        self.data(peer, channel, response)
                else:
                    self.data(peer, channel, b"echo: " + data + b"\n")
            elif code == 97 and channel is not None:
                if fields.integer() == 1:
                    peer.send(b"\x61" + u32(forward_channel))
                    forward_channel = None
                else:
                    peer.send(b"\x61" + u32(channel))
                    return

    @staticmethod
    def data(peer, channel, data):
        peer.send(b"\x5e" + u32(channel) + string(data))


if __name__ == "__main__":
    with socketserver.TCPServer(("127.0.0.1", 0), Handler) as server:
        server.identity = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        server.password_attempts = 0
        server.count_path = Path(os.environ["SSH_BUILD_FIXTURE_COUNT"])
        server.count_path.write_text("0", encoding="utf-8")
        Path(os.environ["SSH_BUILD_FIXTURE_PORT"]).write_text(str(server.server_address[1]), encoding="utf-8")
        print(server.server_address[1], flush=True)
        server.serve_forever()
