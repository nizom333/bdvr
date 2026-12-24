This task is a bug.
1. Before any theory, make one command that fails on exactly this bug (the reported symptom, not an error nearby) and run it. Cannot reproduce it: do not fix by guess, hand in a `question`.
2. Shrink the example while it still fails: drop input, data and steps one at a time.
3. Write down 3–5 hypotheses, each with its prediction ("if X is the cause, changing Y stops the failure"). Test the likeliest first, changing one thing at a time.
4. Start every temporary debug line with one tag, such as `[DEBUG-a4f2]`; before the commit remove them all and `grep` for the tag.
5. Keep the shrunk example as a test, then fix and run the first command again. No place where a test can catch the real bug: that is itself a finding for `noticed`; a shallower test proves nothing.
In the report: `verified` names the test and says it failed without the fix; `changed` names the cause and why the checks missed it.
