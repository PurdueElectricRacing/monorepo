use std::collections::HashSet;

const TEST_SUPERDBC_JSON: &str = r#"{
  "content_hash": "0000000000000000000000000000000000000000000000000000000000000001",
  "versions": {
    "schema_version": "1.1",
    "hash": "abc1234"
  },
  "buses": {
    "VCAN": {
      "bus_id": 0,
      "baud_rate": 500000,
      "nodes": [{ "name": "MAIN", "is_external": false }],
      "messages": [
        {
          "id": 256,
          "is_extended_id": false,
          "message_name": "vcan_speed",
          "transmitter": "MAIN",
          "receivers": [],
          "length_bytes": 2,
          "nominal_period_ms": 100,
          "priority": 1,
          "description": "Vehicle speed",
          "signals": [
            {
              "signal_name": "speed",
              "description": "Speed in km/h",
              "data_type": "uint16_t",
              "raw_type": "unsigned",
              "start_bit": 0,
              "bit_length": 16,
              "byte_order": "little_endian",
              "scale": 0.1,
              "offset": 0.0,
              "limits": null,
              "unit": "km/h",
              "choices": null,
              "display_format": "1f"
            }
          ]
        },
        {
          "id": 257,
          "is_extended_id": false,
          "message_name": "gps_time",
          "transmitter": "MAIN",
          "receivers": [],
          "length_bytes": 8,
          "nominal_period_ms": 1000,
          "priority": 2,
          "description": "GPS UTC time",
          "signals": [
            {
              "signal_name": "year",
              "description": "Year offset from 2000",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 0,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "",
              "choices": null,
              "display_format": null
            },
            {
              "signal_name": "month",
              "description": "Month",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 8,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "",
              "choices": null,
              "display_format": null
            },
            {
              "signal_name": "day",
              "description": "Day",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 16,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "",
              "choices": null,
              "display_format": null
            },
            {
              "signal_name": "hour",
              "description": "Hour",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 24,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "",
              "choices": null,
              "display_format": null
            },
            {
              "signal_name": "minute",
              "description": "Minute",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 32,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "",
              "choices": null,
              "display_format": null
            },
            {
              "signal_name": "second",
              "description": "Second",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 40,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "",
              "choices": null,
              "display_format": null
            },
            {
              "signal_name": "millisecond",
              "description": "Millisecond",
              "data_type": "uint16_t",
              "raw_type": "unsigned",
              "start_bit": 48,
              "bit_length": 16,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "ms",
              "choices": null,
              "display_format": null
            }
          ]
        }
      ]
    },
    "MCAN": {
      "bus_id": 1,
      "baud_rate": 500000,
      "nodes": [{ "name": "DASH", "is_external": false }],
      "messages": [
        {
          "id": 258,
          "is_extended_id": false,
          "message_name": "mcan_status",
          "transmitter": "DASH",
          "receivers": [],
          "length_bytes": 1,
          "nominal_period_ms": 100,
          "priority": 1,
          "description": "MCAN status",
          "signals": [
            {
              "signal_name": "ok",
              "description": "Status flag",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 0,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "",
              "choices": null,
              "display_format": null
            }
          ]
        }
      ]
    },
    "CCAN": {
      "bus_id": 2,
      "baud_rate": 250000,
      "nodes": [{ "name": "ABOX", "is_external": false }],
      "messages": [
        {
          "id": 259,
          "is_extended_id": false,
          "message_name": "ccan_charge",
          "transmitter": "ABOX",
          "receivers": [],
          "length_bytes": 1,
          "nominal_period_ms": 500,
          "priority": 2,
          "description": "CCAN charge",
          "signals": [
            {
              "signal_name": "active",
              "description": "Charging active",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 0,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "",
              "choices": null,
              "display_format": null
            }
          ]
        }
      ]
    },
    "SCAN": {
      "bus_id": 3,
      "baud_rate": 500000,
      "nodes": [{ "name": "TV", "is_external": false }],
      "messages": [
        {
          "id": 260,
          "is_extended_id": false,
          "message_name": "scan_torque",
          "transmitter": "TV",
          "receivers": [],
          "length_bytes": 1,
          "nominal_period_ms": 10,
          "priority": 1,
          "description": "SCAN torque",
          "signals": [
            {
              "signal_name": "torque",
              "description": "Torque command",
              "data_type": "uint8_t",
              "raw_type": "unsigned",
              "start_bit": 0,
              "bit_length": 8,
              "byte_order": "little_endian",
              "scale": 1.0,
              "offset": 0.0,
              "limits": null,
              "unit": "Nm",
              "choices": null,
              "display_format": null
            }
          ]
        }
      ]
    }
  }
}"#;

#[test]
fn superdbc_from_json_and_from_json_bytes() {
    let from_str = daqcore::superdbc::database::Database::from_json(TEST_SUPERDBC_JSON)
        .expect("valid SuperDBC JSON");
    let from_bytes =
        daqcore::superdbc::database::Database::from_json_bytes(TEST_SUPERDBC_JSON.as_bytes())
            .expect("valid SuperDBC bytes");

    assert_eq!(
        from_str.content_hash(),
        "0000000000000000000000000000000000000000000000000000000000000001"
    );
    assert_eq!(from_str.version_hash(), "abc1234");
    assert_eq!(from_str.schema_version(), "1.1");
    assert_eq!(from_str.buses().len(), 4);
    assert_eq!(from_bytes.buses().len(), 4);

    assert!(matches!(
        daqcore::superdbc::database::Database::from_json_bytes(&[0xff, 0xfe, 0xfd]),
        Err(daqcore::superdbc::error::ParseError::InvalidJson(_))
    ));

    let wrong_version =
        TEST_SUPERDBC_JSON.replace(r#""schema_version": "1.1""#, r#""schema_version": "2.0""#);
    assert!(matches!(
        daqcore::superdbc::database::Database::from_json(&wrong_version),
        Err(daqcore::superdbc::error::ParseError::UnsupportedSchemaVersion { found }) if found == "2.0"
    ));
}

#[test]
fn time_pure_arithmetic() {
    let t0 = daqcore::time::Time::from_unix_millis(1_700_000_000_000);
    let t1 = t0.offset(2_500);
    assert_eq!(t0.unix_millis(), 1_700_000_000_000);
    assert_eq!(t1.unix_millis(), 1_700_000_002_500);
    assert!((t1.secs(t0) - 2.5).abs() < 1e-9);
    assert_eq!(
        daqcore::time::Time::from_unix_millis(i64::MAX).offset(10),
        daqcore::time::Time::from_unix_millis(i64::MAX)
    );
}

#[test]
fn log_parse_bytes_decodes_all_four_buses_and_skips_partial_tail() {
    let db = daqcore::superdbc::database::Database::from_json(TEST_SUPERDBC_JSON)
        .expect("valid SuperDBC");

    let frames = [
        daqcore::log_parse::parse::TimestampedFrame::new(
            100,
            256,
            0,
            [0xe8, 0x03, 0, 0, 0, 0, 0, 0],
        )
        .unwrap(),
        daqcore::log_parse::parse::TimestampedFrame::new(110, 258, 1, [1, 0, 0, 0, 0, 0, 0, 0])
            .unwrap(),
        daqcore::log_parse::parse::TimestampedFrame::new(120, 259, 2, [1, 0, 0, 0, 0, 0, 0, 0])
            .unwrap(),
        daqcore::log_parse::parse::TimestampedFrame::new(130, 260, 3, [42, 0, 0, 0, 0, 0, 0, 0])
            .unwrap(),
    ];

    let mut bytes = Vec::new();
    for frame in &frames {
        bytes.extend_from_slice(bytemuck::bytes_of(frame));
    }
    // Append a 5-byte partial frame to verify truncation resilience without cloning/padding.
    bytes.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef, 0x00]);

    let parsed = daqcore::log_parse::parse::parse_log_bytes(&bytes, "test.log", &db);
    assert_eq!(parsed.len(), 4);
    assert_eq!(parsed[0].bus_name, "VCAN");
    assert_eq!(parsed[1].bus_name, "MCAN");
    assert_eq!(parsed[2].bus_name, "CCAN");
    assert_eq!(parsed[3].bus_name, "SCAN");
    assert!((parsed[0].decoded.signal("speed").unwrap().physical() - 100.0).abs() < 1e-6);
    assert_eq!(
        parsed[3].decoded.signal("torque").unwrap().int_rounded(),
        42
    );
}

#[test]
fn log_parse_correlate_reference_year_and_in_memory_csv_table() {
    let db = daqcore::superdbc::database::Database::from_json(TEST_SUPERDBC_JSON)
        .expect("valid SuperDBC");

    // 2027-04-12T15:30:00.000Z and +1000 ms
    let gps0 = daqcore::log_parse::parse::TimestampedFrame::new(
        1000,
        257,
        0,
        [27, 4, 12, 15, 30, 0, 0, 0],
    )
    .unwrap();
    let gps1 = daqcore::log_parse::parse::TimestampedFrame::new(
        2000,
        257,
        0,
        [27, 4, 12, 15, 30, 1, 0, 0],
    )
    .unwrap();
    let speed = daqcore::log_parse::parse::TimestampedFrame::new(
        1500,
        256,
        0,
        [0x2c, 0x01, 0, 0, 0, 0, 0, 0],
    )
    .unwrap();

    let mut bytes = Vec::new();
    for frame in [&gps0, &speed, &gps1] {
        bytes.extend_from_slice(bytemuck::bytes_of(frame));
    }

    let parsed = daqcore::log_parse::parse::parse_log_bytes(&bytes, "gps.log", &db);
    let chunks = daqcore::log_parse::parse::chunk_parsed(parsed);
    assert_eq!(chunks.len(), 1);

    // Explicit reference year outside +/-2 years rejects the GPS points cleanly.
    let parsed_reject = daqcore::log_parse::parse::parse_log_bytes(&bytes, "gps.log", &db);
    let rejected = daqcore::log_parse::correlate::time_correlate_chunks(
        daqcore::log_parse::parse::chunk_parsed(parsed_reject),
        2020,
    );
    assert!(rejected[0].correlation_fn.is_none());
    assert_eq!(
        daqcore::log_parse::table::TableBuilder::chunk_filename("run", 0, &rejected[0]),
        "run_000.csv"
    );

    // Matching reference year correlates and renders deterministic filename + CSV rows.
    let correlated = daqcore::log_parse::correlate::time_correlate_chunks(chunks, 2027);
    assert!(correlated[0].correlation_fn.is_some());
    assert_eq!(
        daqcore::log_parse::table::TableBuilder::chunk_filename("run", 0, &correlated[0]),
        "run_000_2027-04-12T15-30-00.000Z.csv"
    );

    let present: HashSet<_> = correlated[0]
        .parsed_msgs
        .iter()
        .map(|m| m.decoded.key())
        .collect();
    let mut builder = daqcore::log_parse::table::TableBuilder::default();
    builder.create_header_for_messages(&db, &present);

    let mut csv_buf = Vec::new();
    builder
        .write_chunk_table(&mut csv_buf, &correlated[0])
        .expect("CSV write succeeds");
    let csv_text = String::from_utf8(csv_buf).expect("valid UTF-8 CSV");
    assert!(csv_text.contains("vcan_speed"));
    assert!(csv_text.contains("2027-04-12T15:30:00.000Z"));
    assert!(csv_text.contains("30"));
}
