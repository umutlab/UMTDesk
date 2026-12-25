# Security

Please report vulnerabilities privately through **Security → Report a vulnerability** on GitHub, not in a public issue.

UMTDesk opens media files you choose. Videos are parsed by Windows Media Foundation, other formats by the
memory-safe `image` crate with size and memory limits. It needs no administrator
rights. The network is used only by the Discover page: wallhaven.cc for photos and GitHub for our own moving
wallpapers, over HTTPS and to a fixed list of hosts. Nothing about you or your computer is sent.
Only the latest release receives fixes.
