# DAQ Data Path

![DAQ data path](daq_data_path.drawio.png)

## On-Disk `daqstore` Layout

A `daqstore` directory is self-contained and organized into three parts:

```text
<store_dir>/
├── daqstore.db                     # SQLite metadata DB
├── superdbcs/
│   └── <sha256>.json               # Content-addressed SuperDBC JSON blobs
└── partitions/
    └── <partition_id>/             # Immutable 4-file Zstd Parquet directory (part_<16 hex>)
        ├── full_res.parquet        # Native collection rate
        ├── overview_10hz.parquet   # 100 ms min/max/mean/count buckets
        ├── overview_1hz.parquet    # 1000 ms min/max/mean/count buckets
        └── states.parquet          # RLE intervals for discrete / enum / fault signals
```

