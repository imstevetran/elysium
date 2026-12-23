# RFCs: proposing a change to the language

An RFC ("request for comments") is how a change to the language, or to
what every target does, is proposed and decided. Fixes, ports, examples
and docs don't need one: open a pull request.

1. Copy [0000-template.md](0000-template.md) to `rfcs/0000-short-name.md`
   and fill it in. Short is fine; examples matter more than prose.
2. Open a pull request with only that file. Its number becomes the RFC's
   number (rename the file to it).
3. The discussion happens on the pull request. When it settles, the lead
   maintainer merges it (accepted) or closes it with the reason (declined).
4. An accepted RFC is built in pull requests that link to it. It's done
   when its examples are in `core/examples` and print the same on every
   target.

Accepted RFCs stay here, so the reasons for the language's shape can be
found later.
