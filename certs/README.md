What belongs here: the keyring of certificates the kernel trusts, and the blacklist of certificates it refuses.

Linux keeps this in `linux-7.3.10/certs/`: `system_keyring.c`, `blacklist.c`, `blacklist_hashes.c`, `extract-cert.c`, `revocation_certificates.S`.

Nothing is here yet.
