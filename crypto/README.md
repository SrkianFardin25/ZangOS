What belongs here: the cryptographic API and the ciphers behind it: what a subsystem calls instead of carrying its own.

Linux keeps this in `linux-7.3.10/crypto/`: `api.c`, `aes.c`, `ahash.c`, `skcipher.c`, `shash.c`, and the `asymmetric_keys/` and `async_tx/` folders.

Nothing is here yet.
