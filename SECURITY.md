# Security

## Reporting a problem

Please don't open a public issue for a security problem. Report it
privately on GitHub: the repository's **Security** tab, then **Report a
vulnerability**. Only the maintainers see it. You'll get an answer within
seven days, and a fix or a plan within thirty.

Useful things to include: the Elysium version (`elysium --version`), the
target (native, web, Flutter, SwiftUI, Compose, Arduino), a small program
that shows the problem, and what an attacker gains.

## What counts

- The compiler producing code that does something the source doesn't say
  (a check left out, memory used after it's freed in native code).
- The runtimes: the HTTP server, TLS, `auth`, the crypto in `string`
  (`sha256`, `hmac`, `pbkdf2`), file and process access.
- `elysium add` and the registry: a package that runs code when it's
  added, a port that changes what a package does, a way to publish over
  someone else's package.
- The MCP server (`elysium mcp`) reaching outside the project it was started in.

## Versions that get fixes

Elysium is before 1.0: fixes go into the latest release only. Upgrade with
`npm install -g elysium-lang@latest`.
