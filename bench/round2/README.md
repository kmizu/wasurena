# Second measurement: changing a program, and finishing a crashed run

16 fresh Claude Haiku subagents, 4 per task and language, on 2026-12-27. The author of the language wrote the tasks.

- **Change** (`w*` Wasurena, `p*` Python): four changes to a program of about 300 lines (`shop.*`, `CHANGES.md`). Graded with 1,500 hidden inputs (`grade_change.py`).
- **Resume** (`r*` Wasurena, `s*` Python): three crashed payout runs, 40 rows each (`payouts.*`, `RESUME.md`). Graded by the records of a mock bank (`grade_resume.py`).

Runs 1 and 2 got a request that warned about side effects or named the hidden tests. All of those were perfect, so runs 3 and 4 got a short request without warnings. Both sides could run whatever tools they liked.

| | Wasurena | Python |
| --- | --- | --- |
| Change: programs with every hidden input right | 4/4 | 4/4 |
| Resume: days with no payment or mail lost or doubled | 12/12 | 12/12 |
| Change: tokens, mean | 82,555 | 66,259 |
| Resume: tokens, mean | 71,484 | 59,280 |
| Change: seconds, mean | 119 | 62 |
| Resume: seconds, mean | 79 | 61 |

Tokens and seconds are what the agent runner reported: change `w` 75102 99322 77043 78753, `p` 66814 72802 63340 62081; resume `r` 77175 68426 65937 74398, `s` 60098 59854 56391 60777. They include the fixed cost of starting an agent.

Preparing the resume task found two faults in Wasurena 0.3.0, fixed before the runs: a run whose `main` returned `Err` counted as finished and could not go on, and the lost answer of a `net.post` could not be supplied. The scripts hold the paths of the machine they ran on (`/tmp/b2`, `/tmp/b2p`).
