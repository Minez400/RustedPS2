//! Zero-dependency procedural macros for ergonomic PlayStation 2 Rust authoring.

use proc_macro::{TokenStream, TokenTree};

fn find_ident_after_keyword(tokens: &TokenStream, keyword: &str) -> Option<String> {
    let mut expect_ident = false;
    for tt in tokens.clone() {
        match tt {
            TokenTree::Ident(id) => {
                if expect_ident {
                    return Some(id.to_string());
                }
                if id.to_string() == keyword {
                    expect_ident = true;
                }
            }
            TokenTree::Group(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {
                expect_ident = false;
            }
        }
    }
    None
}

/// Marks the PlayStation 2 game entry function, automatically wiring:
/// - `#![no_std]` bare-metal `#[panic_handler]` on PS2 MIPS builds (zero `asm!` needed in user crate)
/// - `extern "C" fn ps2_main() -> !` runtime boot + automatic cooked `.rpak` mounting
///
/// Example:
/// ```ignore
/// #[ps2::main]
/// fn main() {
///     while next_frame() {
///         show_debug();
///     }
/// }
/// ```
#[proc_macro_attribute]
pub fn main(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let fn_name = find_ident_after_keyword(&item, "fn").unwrap_or_else(|| "main".to_string());
    let mut out = item.to_string();

    let has_auto_rpak = std::env::var_os("OUT_DIR")
        .map(std::path::PathBuf::from)
        .is_some_and(|dir| dir.join("rustedps2_rpak.rs").is_file());

    let rpak_glue = if has_auto_rpak {
        r#"
mod __rustedps2_auto_rpak {
    include!(concat!(env!("OUT_DIR"), "/rustedps2_rpak.rs"));
}
let rpak = Some(__rustedps2_auto_rpak::RPAK_BYTES);
"#
    } else {
        "let rpak: Option<&'static [u8]> = None;"
    };

    let glue = format!(
        r#"
#[cfg(all(target_arch = "mips", not(test)))]
#[panic_handler]
fn __rustedps2_panic_handler(_info: &core::panic::PanicInfo<'_>) -> ! {{
    ::ps2::__rt::halt_forever()
}}

#[cfg(target_arch = "mips")]
#[no_mangle]
pub extern "C" fn ps2_main() -> ! {{
    {rpak_glue}
    ::ps2::__rt::boot_and_run(rpak, {fn_name})
}}
"#
    );

    out.push_str(&glue);
    out.parse().expect("generated #[ps2::main] glue must parse")
}

/// Marks a Pyrite64-style entity script struct (`#[ps2::script]`), attaching compile-time name
/// metadata while keeping its public fields discoverable by RustedPS2 Studio's Inspector.
#[proc_macro_attribute]
pub fn script(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let Some(struct_name) = find_ident_after_keyword(&item, "struct") else {
        return item;
    };
    let mut out = item.to_string();
    let glue = format!(
        r#"
impl ::ps2::__rt::ScriptType for {struct_name} {{
    const SCRIPT_NAME: &'static str = "{struct_name}";
}}
"#
    );
    out.push_str(&glue);
    out.parse().expect("generated #[ps2::script] glue must parse")
}
