"""Loopback FTP and FTPS servers for exercising the transport adapter."""

import datetime
import ipaddress
import json
import os
import socket
import socketserver
import ssl
import sys
import threading
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID


def tls(folder):
    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    identity = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "SSH Build test CA")])
    now = datetime.datetime.now(datetime.timezone.utc)
    cert = (x509.CertificateBuilder().subject_name(identity).issuer_name(identity)
            .public_key(key.public_key()).serial_number(x509.random_serial_number())
            .not_valid_before(now - datetime.timedelta(minutes=5))
            .not_valid_after(now + datetime.timedelta(hours=1))
            .add_extension(x509.BasicConstraints(ca=True, path_length=None), critical=True)
            .add_extension(x509.SubjectAlternativeName([x509.IPAddress(ipaddress.ip_address("127.0.0.1"))]), critical=False)
            .sign(key, hashes.SHA256()))
    bundle = folder / "fixture-ca.pem"
    bundle.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    private = folder / "fixture-key.pem"
    private.write_bytes(key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(bundle, private)
    private.unlink()
    return context, bundle


class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        sock = self.request
        sock.settimeout(8)
        passive = None
        secure = False
        data_tls = False
        authorized = False
        files = {"hello.txt": b"ftp fixture content\n"}
        directories = set()
        pending = None
        try:
            if self.server.mode == "implicit":
                sock = self.server.context.wrap_socket(sock, server_side=True)
                secure = True
            stream = sock.makefile("rb")

            def send(message):
                sock.sendall(message.encode() + b"\r\n")

            send("220 SSH Build FTP fixture")
            while True:
                line = stream.readline(8192)
                if not line:
                    break
                command, _, arg = line.decode().strip("\r\n").partition(" ")
                filename = arg.removeprefix("./").removeprefix("/")
                if command == "AUTH" and self.server.mode == "explicit" and arg.upper() in ("TLS", "SSL"):
                    send("234 Proceed with TLS")
                    stream.close()
                    sock = self.server.context.wrap_socket(sock, server_side=True)
                    stream = sock.makefile("rb")
                    secure = True
                elif command == "USER":
                    if self.server.mode != "plain" and not secure:
                        raise AssertionError("FTP login was sent before TLS")
                    send("331 Password required")
                elif command == "PASS":
                    authorized = arg == "local-fixture-only"
                    send("230 Welcome" if authorized else "530 Login incorrect")
                elif command == "QUIT":
                    send("221 Bye")
                    break
                elif not authorized:
                    send("530 Please login")
                elif command == "PBSZ":
                    send("200 PBSZ=0")
                elif command == "PROT" and arg == "P" and secure:
                    data_tls = True
                    send("200 Private data")
                elif command == "PWD":
                    send('257 "/" is current directory')
                elif command in ("TYPE", "CWD", "CDUP"):
                    send("200 OK" if command == "TYPE" else "250 OK")
                elif command == "SIZE":
                    send(f"213 {len(files[filename])}" if filename in files else "550 Missing")
                elif command == "EPSV":
                    if passive is not None:
                        passive.close()
                    passive = socket.create_server(("127.0.0.1", 0))
                    passive.settimeout(8)
                    send(f"229 Entering Extended Passive Mode (|||{passive.getsockname()[1]}|)")
                elif command in ("MLSD", "RETR", "STOR") and passive is not None:
                    if self.server.mode != "plain" and not data_tls:
                        raise AssertionError("FTPS data channel was requested without PROT P")
                    if command == "RETR" and filename not in files:
                        send("550 Missing")
                        continue
                    send("150 Opening data connection")
                    data, _ = passive.accept()
                    data.settimeout(8)
                    if data_tls:
                        data = self.server.context.wrap_socket(data, server_side=True)
                    if command == "MLSD":
                        rows = [f"type=file;size={len(content)}; {name}\r\n" for name, content in files.items()]
                        rows += [f"type=dir; {name}\r\n" for name in directories]
                        data.sendall("".join(rows).encode())
                    elif command == "RETR":
                        data.sendall(files[filename])
                    else:
                        files[filename] = data.makefile("rb").read(512 * 1024)
                    if data_tls:
                        try:
                            data = data.unwrap()
                        except (OSError, TimeoutError):
                            pass
                    data.close()
                    passive.close()
                    passive = None
                    send("226 Complete")
                elif command == "MKD":
                    directories.add(filename)
                    send(f'257 "{filename}" created')
                elif command == "RNFR" and filename in files:
                    pending = filename
                    send("350 Destination required")
                elif command == "RNTO" and pending is not None:
                    files[filename] = files.pop(pending)
                    pending = None
                    send("250 Renamed")
                elif command == "DELE" and filename in files:
                    del files[filename]
                    send("250 Deleted")
                else:
                    send("502 Unsupported fixture command")
        except (EOFError, ConnectionError, TimeoutError, ssl.SSLError) as error:
            if os.environ.get("SSH_BUILD_TRACE_FIXTURE"):
                print(f"{self.server.mode}: {error}", file=sys.stderr, flush=True)
        finally:
            if passive is not None:
                passive.close()
            sock.close()


if __name__ == "__main__":
    signal = Path(os.environ["SSH_BUILD_FTP_PORTS"])
    context, ca = tls(signal.parent)
    details = {"ca": str(ca)}
    for mode in ["plain", "explicit", "implicit"]:
        server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Handler)
        server.mode, server.context = mode, context
        details[mode] = server.server_address[1]
        threading.Thread(target=server.serve_forever, daemon=True).start()
    signal.write_text(json.dumps(details), encoding="utf-8")
    threading.Event().wait()
