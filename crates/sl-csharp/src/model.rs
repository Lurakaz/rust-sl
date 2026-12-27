//! Reads the declarations of `sl-plugin`: its macros, enums and structs.
use proc_macro2::TokenStream;
use quote::ToTokens;
use std::collections::BTreeMap;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{braced, parenthesized, Attribute, Expr, Fields, Ident, Item, Lit, Meta, Token, Type};

/// A type as both sides write it.
#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Bool,
    U8,
    U16,
    U32,
    U64,
    I16,
    I32,
    I64,
    F32,
    F64,
    Text,
    Bytes,
    Option(Box<Ty>),
    List(Box<Ty>),
    Tuple(Vec<Ty>),
    Floats(usize),
    Named(String),
}
impl Ty {
    pub fn read(ty: &Type) -> Self {
        match ty {
            Type::Reference(r) => match &*r.elem {
                Type::Slice(_) => Self::Bytes,
                other => Self::read(other),
            },
            Type::Tuple(t) => Self::Tuple(t.elems.iter().map(Self::read).collect()),
            Type::Array(a) => {
                let Expr::Lit(syn::ExprLit { lit: Lit::Int(n), .. }) = &a.len else { panic!("an array without a number") };
                Self::Floats(n.base10_parse().unwrap())
            }
            Type::Path(p) => {
                let last = p.path.segments.last().unwrap();
                let inner = || match &last.arguments {
                    syn::PathArguments::AngleBracketed(a) => match a.args.first() {
                        Some(syn::GenericArgument::Type(t)) => Self::read(t),
                        _ => panic!("{}", ty.to_token_stream()),
                    },
                    _ => panic!("{}", ty.to_token_stream()),
                };
                match last.ident.to_string().as_str() {
                    "bool" => Self::Bool,
                    "u8" => Self::U8,
                    "u16" => Self::U16,
                    "u32" => Self::U32,
                    "u64" => Self::U64,
                    "i16" => Self::I16,
                    "i32" => Self::I32,
                    "i64" => Self::I64,
                    "f32" => Self::F32,
                    "f64" => Self::F64,
                    "str" | "String" => Self::Text,
                    "Option" => Self::Option(Box::new(inner())),
                    "Vec" => match inner() {
                        Self::U8 => Self::Bytes,
                        other => Self::List(Box::new(other)),
                    },
                    name => Self::Named(name.into()),
                }
            }
            _ => panic!("no idea what {} is in C#", ty.to_token_stream()),
        }
    }
}

pub struct Field {
    pub name: String,
    pub ty: Ty,
    pub docs: Vec<String>,
}
pub struct Call {
    pub name: String,
    /// The number both sides know it by.
    pub id: u32,
    pub change: bool,
    pub hidden: bool,
    pub args: Vec<Field>,
    pub answer: Option<Ty>,
    pub docs: Vec<String>,
}
/// A handle with its calls, or a module.
pub struct Group {
    pub name: String,
    pub docs: Vec<String>,
    pub calls: Vec<Call>,
}
pub struct Event {
    pub name: String,
    pub id: u32,
    /// `after`, `cancel` or `change`.
    pub kind: String,
    pub fields: Vec<Field>,
    pub docs: Vec<String>,
}
pub struct Variant {
    pub name: String,
    pub docs: Vec<String>,
    /// Without names if it is written like a tuple.
    pub fields: Vec<Field>,
}
pub struct Enum {
    pub name: String,
    pub docs: Vec<String>,
    /// The number of the first one.
    pub first: i32,
    pub default: usize,
    pub variants: Vec<Variant>,
}
impl Enum {
    /// Whether some variants carry values.
    pub fn is_union(&self) -> bool {
        self.variants.iter().any(|v| !v.fields.is_empty())
    }
}
pub struct Flags {
    pub name: String,
    pub docs: Vec<String>,
    pub ty: Ty,
    pub values: Vec<(String, String, Vec<String>)>,
}
pub struct Struct {
    pub name: String,
    pub docs: Vec<String>,
    pub fields: Vec<Field>,
}

#[derive(Default)]
pub struct Model {
    pub handles: Vec<Group>,
    pub modules: Vec<Group>,
    pub events: Vec<Event>,
    pub enums: Vec<Enum>,
    pub flags: Vec<Flags>,
    pub structs: Vec<Struct>,
}

pub fn docs(attrs: &[Attribute]) -> Vec<String> {
    attrs
        .iter()
        .filter_map(|a| match &a.meta {
            Meta::NameValue(v) if v.path.is_ident("doc") => match &v.value {
                Expr::Lit(syn::ExprLit { lit: Lit::Str(s), .. }) => Some(s.value().trim().to_string()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}
fn hidden(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| matches!(&a.meta, Meta::List(l) if l.path.is_ident("doc") && l.tokens.to_string() == "hidden"))
}
/// The text `stringify!` makes, for the numbers. `id` does not look at spaces.
fn text(tokens: &impl ToTokens) -> String {
    tokens.to_token_stream().to_string().replace([' ', '\n'], "")
}
fn list<T>(input: ParseStream, item: impl Fn(ParseStream) -> syn::Result<T>) -> syn::Result<Vec<T>> {
    let mut all = Vec::new();
    while !input.is_empty() {
        all.push(item(input)?);
    }
    Ok(all)
}

struct RawField {
    field: Field,
    ty: String,
}
fn field(input: ParseStream) -> syn::Result<RawField> {
    let docs = docs(&input.call(Attribute::parse_outer)?);
    let name: Ident = input.parse()?;
    input.parse::<Token![:]>()?;
    let ty: Type = input.parse()?;
    input.parse::<Option<Token![,]>>()?;
    Ok(RawField { field: Field { name: name.to_string(), ty: Ty::read(&ty), docs }, ty: text(&ty) })
}
fn call(input: ParseStream, owner: &str) -> syn::Result<Call> {
    let attrs = input.call(Attribute::parse_outer)?;
    let kind: Ident = input.parse()?;
    let name: Ident = input.parse()?;
    let inner;
    parenthesized!(inner in input);
    let args = list(&inner, field)?;
    let answer: Option<Type> = if input.parse::<Option<Token![->]>>()?.is_some() { Some(input.parse()?) } else { None };
    input.parse::<Token![;]>()?;
    let types: String = args.iter().map(|a| format!("{},", a.ty)).collect();
    let signature = format!("{owner}{name}({types}){}", answer.as_ref().map(text).unwrap_or_default());
    Ok(Call {
        name: name.to_string(),
        id: sl_plugin::abi::id(&signature),
        change: kind == "act",
        hidden: hidden(&attrs),
        args: args.into_iter().map(|a| a.field).collect(),
        answer: answer.as_ref().map(Ty::read),
        docs: docs(&attrs),
    })
}
fn group(input: ParseStream, separator: &str, names: usize) -> syn::Result<Group> {
    let docs = docs(&input.call(Attribute::parse_outer)?);
    let name: Ident = input.parse()?;
    for _ in 1..names {
        input.parse::<Token![,]>()?;
        input.parse::<Ident>()?;
    }
    let inner;
    braced!(inner in input);
    let owner = format!("{name}{separator}");
    Ok(Group { name: name.to_string(), docs, calls: list(&inner, |i| call(i, &owner))? })
}
fn event(input: ParseStream) -> syn::Result<Event> {
    let docs = docs(&input.call(Attribute::parse_outer)?);
    let kind: Ident = input.parse()?;
    let name: Ident = input.parse()?;
    let inner;
    braced!(inner in input);
    let fields = list(&inner, field)?;
    let types: String = fields.iter().map(|f| format!("{}:{},", f.field.name, f.ty)).collect();
    Ok(Event {
        name: name.to_string(),
        id: sl_plugin::abi::id(&format!("{kind}{name}{{{types}}}")),
        kind: kind.to_string(),
        fields: fields.into_iter().map(|f| f.field).collect(),
        docs,
    })
}

struct Groups(Vec<Group>);
struct Modules(Vec<Group>);
struct Events(Vec<Event>);
struct Names(Enum);
struct Items(Vec<Ident>);
struct FlagSet(Flags);
impl Parse for Groups {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        list(input, |i| group(i, ".", 3)).map(Self)
    }
}
impl Parse for Modules {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        list(input, |i| group(i, "::", 2)).map(Self)
    }
}
impl Parse for Events {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        list(input, event).map(Self)
    }
}
impl Parse for Items {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(Self(Punctuated::<Ident, Token![,]>::parse_terminated(input)?.into_iter().collect()))
    }
}
impl Parse for Names {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let about = docs(&input.call(Attribute::parse_outer)?);
        let name: Ident = input.parse()?;
        let inner;
        braced!(inner in input);
        let mut default = 0;
        let mut variants = Vec::new();
        while !inner.is_empty() {
            let attrs = inner.call(Attribute::parse_outer)?;
            if attrs.iter().any(|a| a.path().is_ident("default")) {
                default = variants.len();
            }
            let variant: Ident = inner.parse()?;
            inner.parse::<Option<Token![,]>>()?;
            variants.push(Variant { name: variant.to_string(), docs: docs(&attrs), fields: Vec::new() });
        }
        Ok(Self(Enum { name: name.to_string(), docs: about, first: 0, default, variants }))
    }
}
impl Parse for FlagSet {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let about = docs(&input.call(Attribute::parse_outer)?);
        let name: Ident = input.parse()?;
        input.parse::<Token![:]>()?;
        let ty: Type = input.parse()?;
        let inner;
        braced!(inner in input);
        let values = list(&inner, |i| {
            let docs = docs(&i.call(Attribute::parse_outer)?);
            let flag: Ident = i.parse()?;
            i.parse::<Token![=]>()?;
            let value: Lit = i.parse()?;
            i.parse::<Option<Token![,]>>()?;
            Ok((flag.to_string(), text(&value), docs))
        })?;
        Ok(Self(Flags { name: name.to_string(), docs: about, ty: Ty::read(&ty), values }))
    }
}

fn fields(fields: &Fields) -> Vec<Field> {
    let read = |f: &syn::Field| Field {
        name: f.ident.as_ref().map(ToString::to_string).unwrap_or_default(),
        ty: Ty::read(&f.ty),
        docs: docs(&f.attrs),
    };
    fields.iter().map(read).collect()
}
impl Model {
    pub fn read() -> Self {
        let mut model = Self::default();
        for source in [
            include_str!("../../sl-plugin/src/types.rs"),
            include_str!("../../sl-plugin/src/command.rs"),
            include_str!("../../sl-plugin/src/settings.rs"),
            include_str!("../../sl-plugin/src/api.rs"),
            include_str!("../../sl-plugin/src/events.rs"),
        ] {
            for item in syn::parse_file(source).expect("sl-plugin compiles").items {
                model.item(item);
            }
        }
        model
    }
    fn item(&mut self, item: Item) {
        fn parse<T: Parse>(tokens: TokenStream) -> T {
            syn::parse2(tokens).unwrap_or_else(|e| panic!("line {}: {e}", e.span().start().line))
        }
        // What the C# side has by hand, because it is not data.
        const BY_HAND: &[&str] = &["Command", "CommandCall"];
        match item {
            Item::Macro(m) if m.ident.is_none() => {
                let tokens = m.mac.tokens;
                match m.mac.path.get_ident().unwrap().to_string().as_str() {
                    "objects" => self.handles.extend(parse::<Groups>(tokens).0),
                    "modules" => self.modules.extend(parse::<Modules>(tokens).0),
                    "events" => self.events.extend(parse::<Events>(tokens).0),
                    "names" => self.enums.push(parse::<Names>(tokens).0),
                    "flags" => self.flags.push(parse::<FlagSet>(tokens).0),
                    "item_types" => {
                        let items = parse::<Items>(tokens).0;
                        let names = std::iter::once("None".into()).chain(items.iter().map(ToString::to_string));
                        let variants = names.map(|name| Variant { name, docs: vec![], fields: vec![] }).collect();
                        let docs = vec!["An item.".into()];
                        self.enums.push(Enum { name: "ItemType".into(), docs, first: -1, default: 0, variants });
                    }
                    other => panic!("no idea what {other}! declares"),
                }
            }
            Item::Enum(e) => {
                let first = match e.variants.first().and_then(|v| v.discriminant.as_ref()) {
                    Some((_, value)) => text(value).parse().unwrap(),
                    None => 0,
                };
                let is_default = |v: &syn::Variant| v.attrs.iter().any(|a| a.path().is_ident("default"));
                let variant = |v: &syn::Variant| {
                    Variant { name: v.ident.to_string(), docs: docs(&v.attrs), fields: fields(&v.fields) }
                };
                self.enums.push(Enum {
                    name: e.ident.to_string(),
                    docs: docs(&e.attrs),
                    first,
                    default: e.variants.iter().position(is_default).unwrap_or(0),
                    variants: e.variants.iter().map(variant).collect(),
                });
            }
            Item::Struct(s) if !BY_HAND.contains(&s.ident.to_string().as_str()) => {
                self.structs.push(Struct { name: s.ident.to_string(), docs: docs(&s.attrs), fields: fields(&s.fields) });
            }
            _ => {}
        }
    }
    /// What the names of the declarations are.
    pub fn kinds(&self) -> BTreeMap<String, Kind> {
        let mut kinds = BTreeMap::new();
        kinds.extend(["Vec3", "Quat", "Look", "Color"].map(|n| (n.to_string(), Kind::Math)));
        kinds.extend(self.handles.iter().map(|h| (h.name.clone(), Kind::Handle)));
        kinds.extend(self.structs.iter().map(|s| (s.name.clone(), Kind::Object)));
        kinds.extend(self.flags.iter().map(|f| (f.name.clone(), Kind::Flags(f.ty.clone()))));
        for e in &self.enums {
            kinds.insert(e.name.clone(), if e.is_union() { Kind::Object } else { Kind::Enum(e.first) });
        }
        kinds
    }
}
#[derive(Clone, Debug)]
pub enum Kind {
    Handle,
    /// Written as the place in the list; the first one has this number.
    Enum(i32),
    Flags(Ty),
    /// A class that reads and writes itself.
    Object,
    /// A value of `Math.cs`.
    Math,
}

