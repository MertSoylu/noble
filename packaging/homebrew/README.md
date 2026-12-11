# Homebrew formula

`noble.rb` installs the ready-made binaries of NOBLE's latest GitHub release (macOS arm64 and x86_64, Linux arm64 and
x86_64) with Homebrew. It is meant for a tap repository, `MertSoylu/homebrew-tap`, as `Formula/noble.rb`, so that

```sh
brew install mertsoylu/tap/noble
```

works. Homebrew finds a tap named `<user>/tap` in the GitHub repository `<user>/homebrew-tap`; the repository must be
public.

## Setting up the tap

1. Create the public repository `MertSoylu/homebrew-tap`.
2. Copy `noble.rb` to `Formula/noble.rb`, `update-formula.sh` to `bin/update-formula.sh` and `bump.yml` to
   `.github/workflows/bump.yml` there, and push.
3. Check: `brew install mertsoylu/tap/noble && noble --version`.

## New releases

`update-formula.sh <version> [formula]` sets the version and the four URLs, and takes each sha256 from the
`<archive>.sha256` file that `release.yml` publishes next to the archive. In the tap, `bump.yml` runs it once a day
(and on a manual run) when a newer release is out, and commits the result; it needs no secret and no change to NOBLE's
release workflow. By hand: `bin/update-formula.sh v1.17.0 && brew audit --strict --online mertsoylu/tap/noble`.

The macOS binaries are ad-hoc signed and not notarized, like the release archives; Homebrew does not set the
quarantine flag on what it downloads, so they run without the `xattr` step a browser download needs.
