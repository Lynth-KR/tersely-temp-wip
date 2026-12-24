Such code is a function, a type, an initialization, a branch or a loop.
Report it only if both of these are true:
- No comment that you leave and no name states a reason for its choice.
  A part of the reason is enough, such as `Most rows are short sums.` above a branch for short sums.
- You can write each of these two lines from the code:
  - The choice: one part of the code that a maintainer can replace with a simpler version, and that simpler version.
    The part is one of these:
    - a second path to a result that one path also reaches
    - a constant that sets a limit, a size or a layout
    - a step that looks redundant in its position, such as a guard, an order or a reset
    - a structure that the code builds by hand where the standard library has one
  - The loss: what the simpler version changes, such as a cost, a failure or a result in some case.
    The code shows this change, and no comment that you leave says that the choice avoids it.

Do not report an accessor, a constructor that only stores its arguments, or a test.
Do not report a common idiom, such as an early return on empty input or a reserve before a loop.
Do not report a choice that the line of principle 7 already marks, because it already waits for its reason.
Report the smallest code that contains the choice, and each choice once.
