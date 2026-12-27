"""Signs the cards used by the tests with a throwaway key. Needs the `cryptography` package.
The private key is not kept: running it again changes the key and the cards together."""
import pathlib
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec, utils

folder = pathlib.Path(__file__).parent.parent / "tests" / "cards"
folder.mkdir(exist_ok=True)
key = ec.generate_private_key(ec.SECP256R1())
point = key.public_key().public_numbers()
# BCRYPT_ECCKEY_BLOB: magic "ECS1", size of each number, X and Y.
(folder / "public.bin").write_bytes(b"ECS1" + (32).to_bytes(4, "little") + point.x.to_bytes(32, "big") + point.y.to_bytes(32, "big"))

def card(file, version, digit):
    line = f"TASKMON-CATALOG/2 clock {version} {digit * 64} Clock|Reloj|Shows the time|Muestra la hora"
    r, s = utils.decode_dss_signature(key.sign(line.encode(), ec.ECDSA(hashes.SHA256())))
    (folder / file).write_bytes((line + "\n" + (r.to_bytes(32, "big") + s.to_bytes(32, "big")).hex() + "\n").encode())

card("clock.txt", "1.0.0", "a")
card("clock-next.txt", "1.10.0", "b")
