import csv
import json
import re
import sys

import pyarrow.parquet as pq

START = re.compile(r"\*\*\*\s*START[^\n]*", re.I)
END = re.compile(r"\*\*\*\s*END OF", re.I)
SHORT_POEMS = {6519, 6520, 6522, 7164}


def body(text):
    text = text.replace("\ufeff", "").replace("\r", "")
    start = START.search(text)
    if start:
        text = text[start.end() :]
    end = END.search(text)
    return text[: end.start()] if end else text


parquet, catalogue, out = sys.argv[1:4]
with open(catalogue, encoding="utf-8") as f:
    known = {
        int(row["Text#"]): row for row in csv.DictReader(f) if row["Type"] == "Text"
    }

count = 0
with open(out, "w") as f:
    for batch in pq.ParquetFile(parquet).iter_batches(batch_size=64):
        for row in batch.to_pylist():
            number = int(json.loads(row["METADATA"])["text_id"])
            text = body(row["TEXT"])
            if number not in known or len(text) < 5000:
                continue
            people = known[number]["Authors"]
            book = {
                "id": number,
                "title": known[number]["Title"],
                "author": people.split(";")[0],
                "people": people,
                "words": 130 if number in SHORT_POEMS else 450,
                "text": text,
            }
            f.write(json.dumps(book, ensure_ascii=False) + "\n")
            count += 1
print(count, "books")
