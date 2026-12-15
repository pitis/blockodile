name: Test coverage
schedule: every Wednesday at 9am
description: The riskiest code without a test, and tests for one piece of it in a pull request

Find the code in this project that most needs a test and has none, and test one piece of it.

1. Learn how the project tests: its test command, where tests live, what they look like. Run its coverage report if it has one; without one, compare the source files with the tests that name them.
2. Rank what is untested by what it would cost if it broke: money, data, security, the paths every user takes, code that changed often lately. Not by size, and not generated code, types or plain wiring.
3. Report the five riskiest gaps: the file or function, what it does, why it matters, what a test would have to prove.
4. Then write tests for one of them, the riskiest you can test well without changing the code under test: its behaviour and its edge cases, in the project's own style. Run them. One pull request.
5. A test that fails because the code is wrong is a finding: report it, keep the test out of the pull request or mark it as the project marks a known failure, and don't fix the code here.

Leave in your memory the gaps you reported and the one you covered (with its pull request).
