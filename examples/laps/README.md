# Lap summary

A synthetic fixture, no private game or real-world data. From this directory
run `thorn check --library`, `thorn test` and `thorn run -- fixtures/laps.csv`.
`thorn build` also writes `target/laps` (`laps.exe` on Windows). The application
reads its argument relative to the project directory when run by Thorn.

Input is deliberately a restricted three-column CSV dialect. Use the exact header
`car,lap,ms`, no quoted fields, nonempty vehicle identifiers without leading
or trailing whitespace, increasing positive lap numbers per car and positive
integer milliseconds up to 86,400,000. Duplicate or reversed laps, malformed
fields and missing files are errors. Results are JSON sorted by quickest lap
then car; the mean rounds down to a whole millisecond.
