# Installation

## Pre-built binaries

Download the archive for your platform from the
[releases page](https://github.com/esteinig/batman/releases), check it against
`SHA256SUMS`, and put the `batman` executable on your `PATH`.

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

## From source

```sh
cargo install --locked --git https://github.com/esteinig/batman
```
