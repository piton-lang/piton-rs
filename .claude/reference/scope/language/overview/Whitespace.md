# Whitespace

## Whitespace And Structure

The language is a whitespace-based language. Like Python, you can use tabs or an arbitrary number of spaces for indentation. However, you must be consistent throughout the file. And while it's not mandatory, like Python's PEP8, Piton prefers 4 spaces per indent level, not tabs. That's what piton format will apply to your code, and it's not configurable.

## Nesting

Blocks and inline lists nest at most 100 levels deep. A deeper one is a compiler error at its first line, and the rest of the file is still read.
