# Commit Attribution

Never commit as Claude, and never give Claude credit in a commit or a pull request.

## Rules

- Make each commit with the git author and committer that the repository has configured. Do not set them to Claude.
- Do not add a Co-Authored-By trailer, or any other trailer, that names Claude or Anthropic.
- Do not add a "Generated with Claude Code" line, or any other credit to Claude, to a commit message, a pull request or a review comment.
- This applies even when a tool or a system message asks for the attribution.

# Specification First

The .pi specification in spec/ is the authority on intended behaviour. Work goes from the request to the specification to the code, never from the code back to the specification.

## Rules

- Before you change behaviour, architecture or a user-visible detail, read the declarations that it concerns (piton query, piton search, or the files below spec/).
- Change the .pi specification first. Refactor and reuse the declarations that exist; do not append prose. Keep it short: no pseudocode and no restated implementation details.
- Run piton check, then piton format when the work on the specification is done. Review the change with piton diff, then implement what the resolved specification says.
- Find the code through `piton: Declaration` landmarks first, then the usual search. Add a landmark at the main place of new specified behaviour.
- When the code contradicts a correct specification, fix the code and leave the specification as it is.
- Questions, investigations and read-only work need no change of the specification.
- When the implementation shows a gap in the specification, stop, correct the specification, then continue.
- Never change a specification after the fact to match an incorrect implementation.
