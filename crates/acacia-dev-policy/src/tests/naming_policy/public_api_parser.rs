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

const RECEIVERS: &str = r#"
pub mod acacia_x
pub struct acacia_x::Pt
impl acacia_x::Pt
pub fn acacia_x::Pt::by_value(self) -> f32
pub fn acacia_x::Pt::by_mut_value(mut self) -> f32
pub fn acacia_x::Pt::borrow(&self) -> f32
pub fn acacia_x::Pt::borrow_mut(&mut self)
pub fn acacia_x::Pt::near<'a>(&'a self, f32) -> impl core::iter::Iterator<Item = &'a f32> + 'a
pub fn acacia_x::Pt::grow<'a>(&'a mut self, f32)
pub fn acacia_x::Pt::share(self: alloc::sync::Arc<Self>)
pub fn acacia_x::Pt::from_ref(&acacia_x::Pt) -> Self
pub fn acacia_x::Pt::from_mut(&mut acacia_x::Pt) -> Self
pub fn acacia_x::Pt::from_scoped<'a>(&'a acacia_x::Pt) -> Self
pub fn acacia_x::Pt::from_scoped_mut<'a>(&'a mut acacia_x::Pt) -> Self
pub fn acacia_x::Pt::from_value(acacia_x::Pt) -> Self
pub fn acacia_x::Pt::origin() -> Self
"#;

#[test]
fn public_api_parser_reads_every_self_receiver_as_a_method_on_self() {
    let lines = render(RECEIVERS, &BTreeMap::new());
    let expected = [
        "acacia-x\tAcacia.Engine\tmethod\tPt\tborrow\tself\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tborrow_mut\tself\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tby_mut_value\tself\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tby_value\tself\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tfrom_mut\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tfrom_ref\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tfrom_scoped\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tfrom_scoped_mut\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tfrom_value\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tgrow\tself\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tnear\tself\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\torigin\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tshare\tself\t",
        "acacia-x\tAcacia.Engine\tstruct\tPt\t\t\t",
    ];
    assert_eq!(lines, expected);
}

const CONTEXT_FIRST: &str = r#"
pub mod acacia_x
pub struct acacia_x::Pt
impl acacia_x::Pt
pub fn acacia_x::Pt::of<'a>(&'a mut acacia_h::ScriptCtx<'_>, acacia_core::Entity) -> core::option::Option<&'a mut Self>
pub fn acacia_x::Pt::sample(ctx: &acacia_h::ScriptCtx<'_>, entity: acacia_core::Entity) -> f32
pub fn acacia_x::Pt::read(&ScriptCtx<'_>)
pub fn acacia_x::Pt::take(acacia_h::ScriptCtx<'_>)
pub fn acacia_x::Pt::later(acacia_core::Entity, &acacia_h::ScriptCtx<'_>)
pub fn acacia_x::Pt::wrapped(&alloc::vec::Vec<acacia_h::ScriptCtx<'_>>)
pub fn acacia_x::Pt::lookalike(&acacia_x::ScriptCtxView)
pub fn acacia_x::Pt::update(&mut self, &mut acacia_h::ScriptCtx<'_>)
"#;

#[test]
fn public_api_parser_marks_a_function_that_borrows_the_script_context_first() {
    let lines = render(CONTEXT_FIRST, &BTreeMap::new());
    let expected = [
        "acacia-x\tAcacia.Engine\tmethod\tPt\tlater\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tlookalike\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tof\tctx|fallible\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tread\tctx\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tsample\tctx\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\ttake\tassoc\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\tupdate\tself\t",
        "acacia-x\tAcacia.Engine\tmethod\tPt\twrapped\tassoc\t",
        "acacia-x\tAcacia.Engine\tstruct\tPt\t\t\t",
    ];
    assert_eq!(lines, expected);
}
