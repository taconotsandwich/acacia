use std::collections::BTreeMap;

use crate::naming_policy::rust_public_api::parse_public_api_output_with_structs;

const SAMPLE: &str = r#"
pub mod acacia_x
pub struct acacia_x::Pt
pub acacia_x::Pt::x: f32
pub acacia_x::Pt::y: f32
pub struct acacia_x::script::Ctx
impl acacia_x::Pt
pub fn acacia_x::Pt::len(&self) -> usize
pub fn acacia_x::Pt::make() -> core::result::Result<Self, ()>
pub const acacia_x::Pt::ORIGIN: Self
impl core::fmt::Debug for acacia_x::Pt
pub fn acacia_x::Pt::fmt(&self, &mut core::fmt::Formatter<'_>) -> core::fmt::Result
pub enum acacia_x::Shape
pub acacia_x::Shape::Circle(f32)
pub acacia_x::Shape::Square
pub enum acacia_x::Holder
pub acacia_x::Holder::Named
pub acacia_x::Holder::Named::len: usize
pub enum acacia_x::Mode
pub acacia_x::Mode::On
pub trait acacia_x::Tick
pub fn acacia_x::Tick::tick(&mut self)
pub type acacia_x::Tick::Output = u8
pub unsafe trait acacia_x::Raw
pub union acacia_x::Bits
pub type acacia_x::Alias = acacia_y::Target
pub fn acacia_x::run(u8) -> Option<u8>
pub fn acacia_x::script::go()
pub fn acacia_x::util::helper()
pub const acacia_x::LIMIT: usize
pub static acacia_x::script::COUNT: usize
pub static mut acacia_x::STATE: u8
pub macro acacia_x::script::emit!
"#;

fn render(text: &str, pub_structs: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    parse_public_api_output_with_structs("acacia-x", "Acacia.Engine", text, pub_structs)
        .iter()
        .map(|entry| entry.to_tsv_line())
        .collect()
}

#[test]
fn public_api_parser_pins_every_item_kind() {
    let mut pub_structs = BTreeMap::new();
    pub_structs.insert("Pt".to_owned(), vec!["x".to_owned(), "y".to_owned()]);
    let lines = render(SAMPLE, &pub_structs);
    let expected = [
        "acacia-x\tAcacia.Engine\tconst\t\tLIMIT\tmods=x\t",
        "acacia-x\tAcacia.Engine\tconst\tPt\tORIGIN\t\t",
        "acacia-x\tAcacia.Engine\tdata_enum\tHolder\t\t\t",
        "acacia-x\tAcacia.Engine\tdata_enum\tShape\t\t\t",
        "acacia-x\tAcacia.Engine\tenum\tMode\t\t\t",
        "acacia-x\tAcacia.Engine\tfield\tPt\tx\t\t",
        "acacia-x\tAcacia.Engine\tfield\tPt\ty\t\t",
        "acacia-x\tAcacia.Engine\tfn\t\tgo\tmods=x\tscript",
        "acacia-x\tAcacia.Engine\tfn\t\thelper\tmods=util\t",
        "acacia-x\tAcacia.Engine\tfn\t\trun\tmods=x|fallible\t",
        "acacia-x\tAcacia.Engine\tmacro\t\temit\t\tscript",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tlen\tself\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tmake\tassoc|fallible\t",
        "acacia-x\tAcacia.Engine\tmethod\tTick\ttick\ttrait\t",
        "acacia-x\tAcacia.Engine\tstatic\t\tCOUNT\t\tscript",
        "acacia-x\tAcacia.Engine\tstatic\t\tSTATE\t\t",
        "acacia-x\tAcacia.Engine\tstruct\tCtx\t\t\tscript",
        "acacia-x\tAcacia.Engine\tstruct\tPt\t\tpub_fields=x,y\t",
        "acacia-x\tAcacia.Engine\ttrait\tRaw\t\t\t",
        "acacia-x\tAcacia.Engine\ttrait\tTick\t\t\t",
        "acacia-x\tAcacia.Engine\ttype_alias\tAlias\t\talias_of=acacia-y::Target\t",
        "acacia-x\tAcacia.Engine\tunion\tBits\t\t\t",
        "acacia-x\tAcacia.Engine\tvariant\tHolder\tNamed\tdata\t",
        "acacia-x\tAcacia.Engine\tvariant\tMode\tOn\tunit\t",
        "acacia-x\tAcacia.Engine\tvariant\tShape\tCircle\tdata\t",
        "acacia-x\tAcacia.Engine\tvariant\tShape\tSquare\tunit\t",
        "acacia-x\tAcacia.Engine\tvariant_field\tHolder::Named\tlen\t\t",
    ];
    assert_eq!(lines, expected);
}
