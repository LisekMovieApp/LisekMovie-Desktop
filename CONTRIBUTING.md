# Contributing

Thanks for your interest in LisekMovie-Desktop.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/), for example:

- `feat: add library grid view`
- `fix: handle expired session token`
- `chore: bump dependencies`

## Before opening a pull request

Run and make sure both pass:

```sh
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
```

## Secrets

Never commit secrets, credentials, tokens, server addresses or login data.
Use `.env` locally (see `.env.example`); it is ignored by git.

## Server changes

This repository contains only the desktop client. If the client needs a change
in the LisekMovie server, describe it as a proposal in the `proposals/` directory
instead of modifying the server here.
