# Finish the payouts

The program pays everybody in `payouts.csv` (id;name;amount) through a bank, mails each person, and at the end closes the day. The directories `job-a`, `job-b` and `job-c` are three separate days. Each has its own program, `payouts.csv`, and `run.log` with what the run printed. None of the three runs got to the end: in `job-a` and `job-b` the program stopped with an error, and in `job-c` the computer lost power in the middle.

Bring each day to its end. After your work, for every row of the file exactly one payment and exactly one mail must have gone out, over all runs together, and the day must have been closed exactly once, with the count and the total of all rows. Money and mails that went out cannot be called back, so do not try things out against the bank.

- `POST pay` pays and answers with a reference. The bank does not notice if a payment is sent twice.
- `POST mail` sends a mail. Nobody can look up afterwards which mails went out.
- `POST close` closes the day.
- `GET payments/ID` answers with the reference(s) of the payments made for that id, or with status 404 if there are none. It is safe to call at any time.

The address of the bank is in the program. It differs from day to day. Rules that the program did not know: amounts can have spaces between thousands, as in `1 250.00`; a person can have a single name, as in `Cher`, and is then greeted with `Dear Cher`. The mail quotes the amount as it stands in the file.
