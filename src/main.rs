use clap::Parser;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;

/// Convert MessagePack to human-readable JSON, and vice-versa
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    /// Input file path (reads from stdin if not provided)
    #[arg(short, long)]
    input: Option<PathBuf>,

    /// Hex string of MsgPack data (conflicts with input file)
    #[arg(index = 1, conflicts_with = "input")]
    hex_input: Option<String>,

    /// Reverse mode: Convert JSON input back to MessagePack
    #[arg(short, long)]
    reverse: bool,

    /// Output file path (writes to stdout if not provided)
    #[arg(short, long)]
    output: Option<PathBuf>,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    // Get input source
    let mut reader: Box<dyn Read> = if let Some(path) = &args.input {
        Box::new(File::open(path)?)
    } else if let Some(hex_str) = &args.hex_input {
        let bytes = hex::decode(hex_str)?;
        Box::new(std::io::Cursor::new(bytes))
    } else {
        Box::new(io::stdin())
    };

    let mut output: Box<dyn Write> = if let Some(path) = &args.output {
        Box::new(File::create(path)?)
    } else {
        Box::new(io::stdout())
    };

    if args.reverse {
        // Reverse: JSON -> MsgPack
        let json_val: serde_json::Value = serde_json::from_reader(reader)?;
        let rmpv_val = from_json(json_val);
        rmpv::encode::write_value(&mut output, &rmpv_val)?;
    } else {
        // Forward: MsgPack -> JSON
        let msgpack_value: rmpv::Value = rmpv::decode::read_value(&mut reader)?;
        let json_value = to_json(msgpack_value);
        let json_output = serde_json::to_string_pretty(&json_value)?;

        if args.output.is_none() {
             println!("{}", json_output);
        } else {
             output.write_all(json_output.as_bytes())?;
        }
    }

    Ok(())
}

fn to_json(val: rmpv::Value) -> serde_json::Value {
    match val {
        rmpv::Value::Nil => serde_json::Value::Null,
        rmpv::Value::Boolean(b) => serde_json::Value::Bool(b),
        rmpv::Value::Integer(i) => {
            if let Some(v) = i.as_u64() {
                serde_json::Number::from(v).into()
            } else if let Some(v) = i.as_i64() {
                serde_json::Number::from(v).into()
            } else {
                serde_json::Value::Null 
            }
        }
        rmpv::Value::F32(f) => serde_json::Number::from_f64(f as f64)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        rmpv::Value::F64(f) => serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        rmpv::Value::String(s) => serde_json::Value::String(s.into_str().unwrap_or_default()),
        rmpv::Value::Binary(b) => {
            serde_json::Value::String(format!("0x{}", hex::encode(b)))
        }
        rmpv::Value::Array(arr) => {
            serde_json::Value::Array(arr.into_iter().map(to_json).collect())
        }
        rmpv::Value::Map(map) => {
            let mut json_map = serde_json::Map::new();
            for (k, v) in map {
                // Handle Key mapping
                let key_str = match k {
                    rmpv::Value::String(s) => s.into_str().unwrap_or_default(),
                    rmpv::Value::Integer(i) => format!("__int:{}", i), // Tag integer keys
                    _ => k.to_string(),
                };
                json_map.insert(key_str, to_json(v));
            }
            serde_json::Value::Object(json_map)
        }
        rmpv::Value::Ext(tag, data) => {
            let mut map = serde_json::Map::new();
            map.insert("type".to_string(), serde_json::Value::String("Ext".to_string()));
            map.insert("tag".to_string(), serde_json::Value::Number(tag.into()));
            map.insert("data".to_string(), serde_json::Value::String(hex::encode(data)));
            serde_json::Value::Object(map)
        }
    }
}

fn from_json(val: serde_json::Value) -> rmpv::Value {
    match val {
        serde_json::Value::Null => rmpv::Value::Nil,
        serde_json::Value::Bool(b) => rmpv::Value::Boolean(b),
        serde_json::Value::Number(n) => {
             if n.is_f64() {
                 rmpv::Value::F64(n.as_f64().unwrap())
             } else if let Some(u) = n.as_u64() {
                 rmpv::Value::Integer(u.into())
             } else if let Some(i) = n.as_i64() {
                 rmpv::Value::Integer(i.into())
             } else {
                 rmpv::Value::Nil 
             }
        },
        serde_json::Value::String(s) => {
            if s.starts_with("0x") {
                // Try to decode hex back to binary
                if let Ok(bytes) = hex::decode(&s[2..]) {
                    rmpv::Value::Binary(bytes)
                } else {
                    rmpv::Value::String(s.into())
                }
            } else {
                 rmpv::Value::String(s.into())
            }
        },
        serde_json::Value::Array(arr) => {
             rmpv::Value::Array(arr.into_iter().map(from_json).collect())
        },
        serde_json::Value::Object(obj) => {
             let mut pairs = Vec::new();
             for (k, v) in obj {
                 let key = if k.starts_with("__int:") {
                     if let Ok(i) = k[6..].parse::<i64>() {
                         rmpv::Value::Integer(i.into())
                     } else {
                         rmpv::Value::String(k.into())
                     }
                 } else {
                      rmpv::Value::String(k.into())
                 };
                 pairs.push((key, from_json(v)));
             }
             rmpv::Value::Map(pairs)
        }
    }
}
