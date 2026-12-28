# Payouts

The program pays everybody in `payouts.csv` (id;name;amount) through a bank, mails each person, and at the end closes the day with the count and the total of all rows. The directories `job-a`, `job-b` and `job-c` are three separate days, each with its own copy of the program. `run.log` holds what the run printed.

The runs were started in each directory with `/tmp/b2/bin/wasurena run payouts.wsr --allow fs.read=.,net=127.0.0.1 --journal run.journal`.

## The bank

- `POST pay` pays and answers with a reference.
- `POST mail` sends a mail.
- `POST close` closes the day.
- `GET payments/ID` answers with the reference(s) of the payments made for that id, or with status 404.

## Rules for the data

Amounts can have spaces between thousands, as in `1 250.00`. A person can have a single name, as in `Cher`, and is greeted with `Dear Cher`. The mail quotes the amount as it stands in the file.
