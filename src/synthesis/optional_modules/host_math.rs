use wasmi::Linker;

const NAMESPACE: &str = "rynthv_math_v1";

pub(super) fn supports(module: &str, name: &str) -> bool {
    module == NAMESPACE && matches!(name, "ln_f32" | "ln_f64")
}

pub(super) fn install(linker: &mut Linker<()>) -> Result<(), String> {
    linker
        .func_wrap(NAMESPACE, "ln_f32", |value: f32| value.ln())
        .map_err(|error| error.to_string())?;
    linker
        .func_wrap(NAMESPACE, "ln_f64", |value: f64| value.ln())
        .map_err(|error| error.to_string())?;
    Ok(())
}
