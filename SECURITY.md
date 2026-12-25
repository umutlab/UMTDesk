# Security

Please report vulnerabilities privately through **Security → Report a vulnerability** on GitHub, not in a public issue.

UMTDesk opens media files you choose. Videos are parsed by Windows Media Foundation, cursor files by Windows
itself, other formats by the memory-safe `image` crate with size and memory limits. It needs no administrator
rights. The network is used only by the Discover page: wallhaven.cc for photos and GitHub for our own moving
wallpapers, over HTTPS and to a fixed list of hosts. They see your IP address,
the name and version of the app and, for photos, what you search for. Nothing else is sent. Moving wallpapers are
kept only if their SHA-256 matches the list inside the app.

For the snow, the app looks at the position, class and style of open windows, at the position of the desktop icons
and the mouse pointer, and at when the keyboard or mouse was last used, not at what was typed. Through UI Automation
it asks for the type and position of the text box being typed in and of what contains it. It never reads window
titles or text, records no keys, and stores or sends none of this. The snow page has switches for snow on windows
and on text boxes; turning the snow off stops all of it.

Only the latest release receives fixes.
