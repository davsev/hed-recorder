# Contributing to Hed

Thanks for helping. Bug reports, ideas, translations and code are all welcome.

## Report a bug or suggest a feature

Open an [issue](../../issues/new/choose). Never attach a real meeting recording or transcript:
issues are public.

## Change the code

1. Install what [Build it yourself](README.md#build-it-yourself) lists.
2. Fork the repository, create a branch, and make the change.
3. Run `cargo test` and `cargo clippy`.
4. Open a pull request that says what changed and how you tested it. Add a screenshot if the
   window looks different.

[How it works](README.md#how-it-works) says what each source file does.

Hed must stay usable for free and without an account: anything that sends audio or text off the
computer has to be something the user turns on.

## Release a new version

Raise `version` in `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, and merge to `main`.
GitHub Actions builds every system, then creates the tag and the release.

## Licence

Contributions are licensed under MIT or Apache-2.0, at the user's option, like the rest of Hed.
