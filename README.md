![](effer.jpg)

![](https://i.imgur.com/EpE9eBD.jpg)

## Press space to see more options
![](https://i.imgur.com/0rpVpDX.jpg)
![](https://i.imgur.com/Z0BtMWw.jpg)

## Color theme can be changed
![](https://i.imgur.com/8TZPHuT.jpg)

Effer is a lightweight CLI encrypted notepad written in Rust. Notes are stored in a single portable binary file (`~/.config/effer/effer.dat` by default) and decrypted only in memory with your password.

## Features

- Add, edit, find, move, swap, delete, and undo edits on notes.
- Add notes at the end (`a`) or start (`A`), with a shortcut (`Backspace`) to edit the last note and memory of the last edited note.
- Case-insensitive substring and regex (`re:...`) search, remembering the last filter (`F`).
- Delete by single number, comma-separated list, range (`1-5`), or regex (`re:...`).
- Move single notes or ranges to an index or by steps (`up`/`down`).
- Paginated display (default 10 notes per page, configurable up to 100) with arrow keys, `Home`/`End`, mouse scroll, direct number navigation (`1-9`), or "show all" (`H`).
- Runs in the terminal's alternate screen so your notes don't linger in terminal scrollback.
- Screensaver mode (`:`) to quickly hide notes from curious eyes.
- Non-interactive output flags (`--print`, `--print2`, `--fprint`..`--fprint4`) for piping into tools like `grep`.
- Import notes from plain text files (replace, append, or prepend), switch between multiple encrypted files (`O`), or remake/reset settings (`R`).
- File stats view (`T`) and secure destroy (`X`) that overwrites the file with random bytes before deleting it.
- Tab path autocompletion with `~` and environment variable expansion.
- Configurable row spacing and RGB color themes (Dark, Light, Purple, individual/all RGB adjustments, invert, undo, or random), plus TOML config import (`--config`).
- Configurable key derivation (`Interactive`, `Sensitive`, or `Plain`) and in-app password/derivation changes (`P`).

## Security

Effer uses modern, standard authenticated encryption (format **v4**):

- **Key derivation:** `Argon2id` (v0x13) with a fresh 16-byte OS-random salt on every save:
  - **Interactive (faster):** 64 MiB memory, 2 iterations.
  - **Sensitive (stronger):** 1 GiB memory, 4 iterations.
  - **Plain:** No encryption (stores raw UTF-8 text with the file header).
- **Cipher:** `XChaCha20-Poly1305` with a fresh 24-byte OS-random nonce on every save.
- **Authenticated header:** Version, derivation mode, salt, and nonce are bound as AEAD associated data (AAD) so tampering or downgrade attempts fail authentication.
- **Safe writes & portability:** Saves are written atomically via a temporary file with `0600` permissions on Unix, and derived keys are zeroized in memory after use. No extra keyfiles or external databases are created, so a single `.dat` file can be backed up or opened on another machine with the same password.
- **Legacy compatibility:** Existing v2 and v3 files are still decrypted transparently and automatically upgraded to v4 on the next save.

> **Note:** While Effer uses well-vetted cryptographic primitives (`argon2` and `chacha20poly1305`), the project has not undergone a formal third-party security audit. Use a strong master password and keep regular backups of your encrypted file.

## Installation & Building

### With Cargo

Requires [Rust](https://www.rust-lang.org/tools/install), `pkg-config`, and `libsodium` (needed for legacy v2/v3 file decryption).

```bash
# Build an optimized release binary
cargo build --release

# Or run a debug build directly
cargo run
```

### With Nix Flakes

```bash
# Build the release package
nix build

# Enter the development shell
nix develop
```

Helper scripts are also included for convenience (they automatically use `nix develop` if `cargo` is not in `PATH`):

```bash
./run.sh [args...]   # Debug run (e.g. ./run.sh /tmp/test.dat)
./test.sh            # Run the test suite (add `-- --skip sensitive` for a fast run)
./check.sh           # Run clippy (-D warnings) and all tests
```

## CLI Arguments

Run `effer --help` (or `cargo run -- --help`) to see all options:

```bash
# Open a specific file
effer /path/to/notes.dat

# Print decrypted notes and pipe to grep
effer --fprint | grep -i something

# Import notes from a text file or apply a TOML settings file
effer --source notes_for_testing.txt
effer --config test_config.toml
```

## License

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE) for details.
