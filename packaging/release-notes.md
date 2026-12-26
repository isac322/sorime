## Which file do I need?

These are packages for Arch Linux and distributions based on it. This command shows the kind of your processor:

```sh
uname -m
```

| It prints | Download |
|---|---|
| `x86_64` (all from AMD and Intel) | **`sorime-@VERSION@-x86_64.pkg.tar.zst`** |
| `aarch64` (64-bit ARM, with Arch Linux ARM) | **`sorime-@VERSION@-aarch64.pkg.tar.zst`** |

The age of the processor does not matter: Sorime chooses the fastest code for it by itself.

Download `SHA256SUMS` too, and install the file:

```sh
sha256sum --check --ignore-missing SHA256SUMS
sudo pacman -U "sorime-@VERSION@-$(uname -m).pkg.tar.zst"
```

For other distributions, [build from the sources](https://github.com/isac322/sorime#from-the-sources).
