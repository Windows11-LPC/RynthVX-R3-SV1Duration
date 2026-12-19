use std::{cell::RefCell, collections::VecDeque, sync::Arc};
use wasmi::{Engine, Linker, Memory, Module, Store, TypedFunc};

const MAX_BYTES: usize = 16 * 1024 * 1024;

struct Runtime {
    store: Store<()>,
    memory: Memory,
    allocate: TypedFunc<i32, i32>,
    release: TypedFunc<(i32, i32), ()>,
    call: TypedFunc<(i32, i32, i32, i32), i64>,
}

impl Runtime {
    fn new(engine: &Engine, module: &Module) -> Result<Self, String> {
        let mut store = Store::new(engine, ());
        let mut linker = Linker::<()>::new(engine);
        super::host_math::install(&mut linker)?;
        let instance = linker
            .instantiate_and_start(&mut store, module)
            .map_err(|error| error.to_string())?;
        let version = instance
            .get_typed_func::<(), i32>(&store, "rynthv_provider_version")
            .map_err(|error| error.to_string())?
            .call(&mut store, ())
            .map_err(|error| error.to_string())?;
        if version != 1 {
            return Err("Unsupported module interface version".into());
        }
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or("Module has no exported memory")?;
        Ok(Self {
            allocate: instance
                .get_typed_func::<i32, i32>(&store, "rynthv_alloc")
                .map_err(|error| error.to_string())?,
            release: instance
                .get_typed_func::<(i32, i32), ()>(&store, "rynthv_free")
                .map_err(|error| error.to_string())?,
            call: instance
                .get_typed_func::<(i32, i32, i32, i32), i64>(&store, "rynthv_call")
                .map_err(|error| error.to_string())?,
            store,
            memory,
        })
    }

    fn transfer(&mut self, bytes: &[u8]) -> Result<(i32, i32), String> {
        if bytes.len() > MAX_BYTES {
            return Err("Module input exceeds 16 MiB".into());
        }
        if bytes.is_empty() {
            return Ok((0, 0));
        }
        let length = bytes.len() as i32;
        let pointer = self
            .allocate
            .call(&mut self.store, length)
            .map_err(|error| error.to_string())?;
        self.memory
            .write(&mut self.store, pointer as u32 as usize, bytes)
            .map_err(|error| error.to_string())?;
        Ok((pointer, length))
    }

    fn run(&mut self, input: &[u8], model: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let (input_pointer, input_length) = self.transfer(input)?;
        let (model_pointer, model_length) = self.transfer(model.unwrap_or_default())?;
        let packed = self
            .call
            .call(
                &mut self.store,
                (input_pointer, input_length, model_pointer, model_length),
            )
            .map_err(|error| error.to_string())? as u64;
        let output_pointer = packed as u32;
        let output_length = (packed >> 32) as u32;
        if output_length as usize > MAX_BYTES {
            return Err("Module response exceeds 16 MiB".into());
        }
        let mut output = vec![0u8; output_length as usize];
        self.memory
            .read(&self.store, output_pointer as usize, &mut output)
            .map_err(|error| error.to_string())?;
        for (pointer, length) in [
            (input_pointer, input_length),
            (model_pointer, model_length),
            (output_pointer as i32, output_length as i32),
        ] {
            if pointer != 0 {
                self.release
                    .call(&mut self.store, (pointer, length))
                    .map_err(|error| error.to_string())?;
            }
        }
        if let Some(value) = extract_envelope_value(&output) {
            return Ok(value.to_vec());
        }
        let envelope: serde_json::Value = serde_json::from_slice(&output)
            .map_err(|error| format!("Invalid module response: {error}"))?;
        if envelope.get("ok").and_then(|value| value.as_bool()) != Some(true) {
            return Err(envelope
                .get("error")
                .and_then(|value| value.as_str())
                .unwrap_or("Module did not return a successful response")
                .to_owned());
        }
        serde_json::to_vec(
            envelope
                .get("value")
                .ok_or("Module response is missing its value")?,
        )
        .map_err(|error| error.to_string())
    }
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn skip_string(bytes: &[u8], mut i: usize) -> Option<usize> {
    if bytes.get(i).copied() != Some(b'"') {
        return None;
    }
    i += 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    None
}

fn skip_value(bytes: &[u8], i: usize) -> Option<usize> {
    let b = *bytes.get(i)?;
    match b {
        b'"' => skip_string(bytes, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < bytes.len() {
                match bytes[j] {
                    b'"' => j = skip_string(bytes, j)?,
                    b'{' | b'[' => {
                        depth += 1;
                        j += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        j += 1;
                        if depth == 0 {
                            return Some(j);
                        }
                    }
                    _ => j += 1,
                }
            }
            None
        }
        _ => {
            let mut j = i;
            while j < bytes.len()
                && !matches!(bytes[j], b',' | b'}' | b']')
                && !bytes[j].is_ascii_whitespace()
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

/// Fast-path slice extraction for `{"ok":true,"value":...}` without building/re-serializing a DOM.
fn extract_envelope_value(bytes: &[u8]) -> Option<&[u8]> {
    let mut i = skip_ws(bytes, 0);
    if bytes.get(i).copied() != Some(b'{') {
        return None;
    }
    i = skip_ws(bytes, i + 1);
    if bytes.get(i).copied() == Some(b'}') {
        return None;
    }
    let mut ok = None;
    let mut value = None;
    loop {
        let key_end = skip_string(bytes, i)?;
        if bytes[i + 1..key_end - 1].contains(&b'\\') {
            return None;
        }
        let key = &bytes[i + 1..key_end - 1];
        i = skip_ws(bytes, key_end);
        if bytes.get(i).copied() != Some(b':') {
            return None;
        }
        let val_start = skip_ws(bytes, i + 1);
        let val_end = skip_value(bytes, val_start)?;
        if key == b"ok" {
            ok = Some(&bytes[val_start..val_end] == b"true");
            if ok != Some(true) {
                return None;
            }
        } else if key == b"value" {
            value = Some(&bytes[val_start..val_end]);
        }
        i = skip_ws(bytes, val_end);
        match bytes.get(i).copied() {
            Some(b',') => i = skip_ws(bytes, i + 1),
            Some(b'}') => {
                i = skip_ws(bytes, i + 1);
                return if i == bytes.len() && ok == Some(true) {
                    value
                } else {
                    None
                };
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::extract_envelope_value;

    #[test]
    fn extracts_value_slice_without_re_encoding() {
        let input = br#"{"ok":true,"value":{"version":2,"controls":[{"text":"a\"b}c","items":[1,2]}]}}"#;
        assert_eq!(
            extract_envelope_value(input),
            Some(&br#"{"version":2,"controls":[{"text":"a\"b}c","items":[1,2]}]}"#[..])
        );
        let reversed = br#" { "value" : [1, 2, 3] , "ok" : true } "#;
        assert_eq!(extract_envelope_value(reversed), Some(&b"[1, 2, 3]"[..]));
        assert_eq!(extract_envelope_value(br#"{"ok":false,"error":"bad"}"#), None);
        assert_eq!(extract_envelope_value(br#"{"ok":true}"#), None);
    }
}

struct CachedRuntime {
    // Retain the actual module: an address alone can be reused after a reload.
    module: Arc<Module>,
    runtime: Runtime,
}

const MAX_RUNTIMES: usize = 8;

thread_local! {
    static RUNTIMES: RefCell<VecDeque<CachedRuntime>> = const { RefCell::new(VecDeque::new()) };
}

pub(super) fn run(
    engine: &Engine,
    module: &Arc<Module>,
    input: &[u8],
    model: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    RUNTIMES.with(|runtimes| {
        let mut runtimes = runtimes
            .try_borrow_mut()
            .map_err(|_| "Optional module runtime is already borrowed")?;
        let mut cached = if let Some(index) = runtimes
            .iter()
            .position(|entry| Arc::ptr_eq(&entry.module, module))
        {
            runtimes.remove(index).ok_or("Optional module runtime was not retained")?
        } else {
            if runtimes.len() >= MAX_RUNTIMES {
                runtimes.pop_back();
            }
            CachedRuntime {
                module: Arc::clone(module),
                runtime: Runtime::new(engine, module)?,
            }
        };
        let result = cached.runtime.run(input, model);
        // A trap may leave allocations or provider state unfinished. Do not reuse it.
        if result.is_ok() {
            runtimes.push_front(cached);
        }
        result
    })
}
