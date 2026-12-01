"""Validate the native libraries and required assets in the packaged Android APK."""

import argparse
from pathlib import Path
import struct
from zipfile import ZIP_STORED, ZipFile


PAGE_SIZE = 16 * 1024
MACHINES = {"arm64-v8a": 183, "x86_64": 62}
REQUIRED_LIBRARIES = {"libssh_build_android.so", "libssh2.so", "libcurl.so"}


def verify_elf(name: str, data: bytes, machine: int) -> None:
    if len(data) < 64 or data[:7] != b"\x7fELF\x02\x01\x01":
        raise ValueError(f"{name} is not a little-endian ELF64 file")
    object_type, actual_machine = struct.unpack_from("<HH", data, 16)
    if object_type != 3 or actual_machine != machine:
        raise ValueError(f"{name} has unexpected ELF type or architecture")

    program_offset = struct.unpack_from("<Q", data, 32)[0]
    entry_size, entry_count = struct.unpack_from("<HH", data, 54)
    if entry_size < 56 or program_offset + entry_size * entry_count > len(data):
        raise ValueError(f"{name} has an invalid ELF program header table")

    load_segments = 0
    for index in range(entry_count):
        offset = program_offset + index * entry_size
        segment_type, _, file_offset, address, _, _, _, alignment = struct.unpack_from("<II6Q", data, offset)
        if segment_type == 1:
            load_segments += 1
            if alignment < PAGE_SIZE or (file_offset - address) % PAGE_SIZE:
                raise ValueError(f"{name} LOAD segment {index} lacks 16 KB alignment")
    if not load_segments:
        raise ValueError(f"{name} has no LOAD segments")


def verify_apk(path: Path) -> None:
    with ZipFile(path) as apk:
        bundle = apk.read("assets/ca-bundle.pem")
        if b"-----BEGIN CERTIFICATE-----" not in bundle:
            raise ValueError("The packaged FTPS CA bundle contains no certificates")

        libraries = {abi: set() for abi in MACHINES}
        for entry in apk.infolist():
            if not entry.filename.startswith("lib/") or not entry.filename.endswith(".so"):
                continue
            _, abi, name = entry.filename.split("/")
            if abi not in MACHINES or name in libraries[abi]:
                raise ValueError(f"Unexpected or duplicate native library {entry.filename}")
            if entry.compress_type != ZIP_STORED:
                raise ValueError(f"Compressed native library {entry.filename}")
            verify_elf(entry.filename, apk.read(entry), MACHINES[abi])
            libraries[abi].add(name)

        for abi, names in libraries.items():
            missing = REQUIRED_LIBRARIES - names
            if missing:
                raise ValueError(f"{abi} is missing {', '.join(sorted(missing))}")
            print(f"{abi}: {', '.join(sorted(names))} · all LOAD segments aligned to 16 KB")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk", type=Path)
    args = parser.parse_args()
    try:
        verify_apk(args.apk)
    except (KeyError, ValueError) as error:
        parser.exit(1, f"APK verification failed: {error}\n")
