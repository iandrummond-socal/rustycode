# Third-party notices

RustyCode is built on other people's open-source work. The two that matter most:

## OpenCode

RustyCode's window is OpenCode's own interface (its renderer, downloaded at build time from the upstream repository and
not copied into this one), and release builds bundle OpenCode's command-line tool. OpenCode is released under the MIT
licence, reproduced here as it requires:

    MIT License
    
    Copyright (c) 2025 opencode
    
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

OpenCode is a trademark of its owners. RustyCode is an independent project and is not affiliated with, endorsed by or
supported by them.

## Tauri and Rust crates

The native shell is built with [Tauri](https://tauri.app) (MIT or Apache-2.0) and the Rust crates listed in
`src-tauri/Cargo.lock`, each under its own licence (mostly MIT or Apache-2.0).
