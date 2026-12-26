## Which file do I need?

These are packages for Arch Linux and distributions based on it. Run this in a terminal:

```sh
uname -m; /lib/ld-linux-x86-64.so.2 --help | grep x86-64-v3
```

| It prints | Download | Processors |
|---|---|---|
| `x86_64` and `x86-64-v3 (supported, searched)` | **`sorime-@VERSION@-x86_64_v3.pkg.tar.zst`** | Most from Intel since 2013 and from AMD since 2015 |
| `x86_64` and `x86-64-v3` without `supported` | **`sorime-@VERSION@-x86_64.pkg.tar.zst`** | Older ones, and some Pentium, Celeron and Atom |
| `aarch64` | **`sorime-@VERSION@-aarch64.pkg.tar.zst`** | 64-bit ARM, with Arch Linux ARM. An error in the second line is normal |

AMD and Intel use the same files. If you are not sure, `sorime-@VERSION@-x86_64.pkg.tar.zst` works on both, but local models that run on the processor are several times slower with it. Online services, and local models on a graphics card, do not need the faster one.

Download `SHA256SUMS` too, and install the file you chose, for example:

```sh
sha256sum --check --ignore-missing SHA256SUMS
sudo pacman -U sorime-@VERSION@-x86_64_v3.pkg.tar.zst
```

For other distributions, [build from the sources](https://github.com/isac322/sorime#from-the-sources).
