# Bare end in native array selectors

RUAT's native script engine supports a bare, unbound `end` as a whole
selector of an existing array variable. The command is unchanged:

~~~text
ruat calc SCRIPT.m [NEW_DIRECTORY]
~~~

For example:

~~~matlab
A = [11 12 13; 21 22 23];
entry = A(end);
column = A(:,end);
row = A(end,:);
corner = A(end,end);
~~~

With one selector, `end` is the number of elements using the existing 1-based
column-major indexing order. With two selectors, it is the last row or column
index in its own position. Real and imaginary planes keep their shape and use
the same selection. An already assigned workspace variable literally named
`end` retains its ordinary native behavior, including in a subscript.

Unbound `end` in offsets, ranges, nested selector expressions or functions
is not supported. No indices are assigned through this syntax. Diagnostics for
the narrowly recognized unbound token retain the original 1-based line and
half-open ASCII column span `C..E`, including indentation and earlier statements
on the same line. Other native errors still have their existing wording. A
failed script transaction does not commit workspace or history changes.

This is a bounded native indexing extension, not compatibility with the
general MATLAB indexing or script language.
