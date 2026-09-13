use naga::valid::{Capabilities, ValidationFlags, Validator};

pub struct Layout {
    pub name: &'static str,
    pub size: u64,
    pub fields: Vec<(&'static str, u64)>,
}

fn shader_struct(source: &str, name: &str) -> String {
    let start = source.find(&format!("struct {name}")).unwrap();
    let end = source[start..].find('}').unwrap() + start + 1;
    format!("{};\n", &source[start..end])
}

pub fn registered_struct(variant_name: &str, name: &str) -> String {
    let set = acacia_post::shader_registry::VARIANT_SETS
        .iter()
        .find(|set| set.name == variant_name)
        .unwrap_or_else(|| panic!("missing registered shader {variant_name}"));
    let variant = acacia_shader::compose_variant(set, &Default::default()).unwrap();
    shader_struct(&variant.wgsl, name)
}

fn check_module(module: &naga::Module, layouts: &[Layout]) {
    for layout in layouts {
        let ty = module
            .types
            .iter()
            .find_map(|(_, ty)| (ty.name.as_deref() == Some(layout.name)).then_some(ty))
            .unwrap_or_else(|| panic!("missing {}", layout.name));
        let naga::TypeInner::Struct { members, span } = &ty.inner else {
            panic!("{} is not a struct", layout.name);
        };
        assert_eq!(u64::from(*span), layout.size, "{} size", layout.name);
        let fields: Vec<_> = members
            .iter()
            .map(|m| (m.name.as_deref().unwrap(), u64::from(m.offset)))
            .collect();
        assert_eq!(fields, layout.fields, "{} offsets", layout.name);
    }
}

pub fn check(wgsl: &str, layouts: &[Layout]) -> String {
    let mut wgsl = wgsl.to_owned();
    for (binding, layout) in layouts.iter().enumerate() {
        wgsl.push_str(&format!(
            "\n@group(0) @binding({binding}) var<uniform> input_{binding}: {};\n",
            layout.name,
        ));
    }
    let module = naga::front::wgsl::parse_str(&wgsl).unwrap();
    let info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .unwrap();
    check_module(&module, layouts);
    let options = naga::back::spv::Options {
        flags: naga::back::spv::WriterFlags::DEBUG,
        ..Default::default()
    };
    let words = naga::back::spv::write_vec(&module, &info, &options, None).unwrap();
    let bytes: Vec<_> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let compiled = naga::front::spv::parse_u8_slice(&bytes, &Default::default()).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&compiled)
        .unwrap();
    check_module(&compiled, layouts);
    let (mut msl, _) =
        naga::back::msl::write_string(&module, &info, &Default::default(), &Default::default())
            .unwrap();
    for layout in layouts {
        // Naga sanitizes member identifiers (including names ending in digits).
        // Match its emitted members in order, excluding inserted byte gaps.
        let declaration = shader_struct(&msl, layout.name);
        let body = declaration
            .split_once('{')
            .unwrap()
            .1
            .split_once('}')
            .unwrap()
            .0;
        let members: Vec<_> = body
            .split(';')
            .map(str::trim)
            .filter(|field| !field.is_empty() && !field.starts_with("char _pad"))
            .map(|field| field.split_whitespace().last().unwrap())
            .collect();
        assert_eq!(members.len(), layout.fields.len());
        msl.push_str(&format!(
            "\nstatic_assert(sizeof({}) == {});\n",
            layout.name, layout.size
        ));
        for (field, (_, offset)) in members.iter().zip(&layout.fields) {
            msl.push_str(&format!(
                "static_assert(__builtin_offsetof({}, {}) == {});\n",
                layout.name, field, offset,
            ));
        }
    }
    msl
}

pub fn compile_msl(source: &str, label: &str) {
    let dir = std::env::temp_dir().join(format!("acacia-post-{label}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("layout.metal");
    std::fs::write(&input, source).unwrap();
    let result = std::process::Command::new("xcrun")
        .args(["-sdk", "macosx", "metal", "-c"])
        .arg(&input)
        .arg("-o")
        .arg(dir.join("layout.air"))
        .output()
        .expect("Metal compiler must be installed for this explicit test");
    std::fs::remove_dir_all(dir).unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
