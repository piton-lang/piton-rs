# Import Line Breaks

## Description

Linebreaks are allowed on imports/exports:
```piton fragment
from ./file import
    FirstThing,
    SecondThing,
    ThirdThing
```
piton format will automatically add linebreaks to imports/exports if there are greater than 2 items or if the line exceeds 80 columns, and it will sort the imports. The use lines come first, then the from lines, each sorted by path, and the names in each line are sorted too. Each run of imports is sorted on its own, also a run after a declaration. A blank line or a declaration ends a run, and no import moves past it.
