extern crate proc_macro;
use proc_macro::TokenStream;
#[proc_macro_attribute]
pub fn command(_a: TokenStream, item: TokenStream) -> TokenStream { item }
#[proc_macro_derive(Serialize, attributes(serde))]
pub fn serialize(_i: TokenStream) -> TokenStream { TokenStream::new() }
