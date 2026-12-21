# Untether

## Description

Moves an installed package from tethers/ to untethered/ inside root, and rewrites any imports.

## Command Name

untether

## Positional Arguments

```
packageName: the name of the package to untether
```

## Named Arguments

```
as: the name to give the untethered package, or names separated by `/`; each one follows the rules of a package name, so the package stays inside untethered/
no-rewrite: Don't rename any imports, simply move the package
```
