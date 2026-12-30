# Third-party notices

## DockPlay

`src/app/dock.rs` finds the rustyfiles Dock the way [DockPlay](https://github.com/maximemchlt/dockplay) does, with parts of its code.

MIT License

Copyright (c) 2026 the DockPlay authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Ideas, without code

Asking Claude Code for its limits with `/usage --safe-mode` and reading its note of the answer is how
[Brimsy](https://github.com/LucasDelcloo/Brimsy) (MIT, copyright (c) 2026 NiAlCa - Notchi and LucasDelcloo - Brimsy) does it. The code in
`src/app/accounts.rs` is this program's own.

## Libraries

The program is built with these crates and those they need: chrono, memchr, rusqlite, serde, serde_json, windows, windows-numerics and winresource.
All of them are offered under the MIT licence, among others. Their texts are in each crate's own repository.
rusqlite brings SQLite with it, which is in the public domain.
