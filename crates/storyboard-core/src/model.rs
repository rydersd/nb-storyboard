use std::collections::BTreeMap;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Project {
    pub schema: String,
    pub title: String,
    pub fps: u32,
    pub format: Format,
    pub scenes: Vec<Scene>,
    pub cuts: Vec<Cut>,
    pub root_cut: String,
    pub stickies: Vec<Sticky>,
    pub layout: Layout,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Format {
    pub width: u32,
    pub height: u32,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Scene {
    pub id: String,
    pub title: String,
    pub takes: Vec<Take>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Take {
    pub id: String,
    pub name: String,
    pub body: TakeBody,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct TakeBody {
    pub duration: f64,
    pub text: TextFields,
    pub keyframes: Vec<Keyframe>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct TextFields {
    #[serde(default)]
    pub voice: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub production: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub continuity: String,
    #[serde(default)]
    pub speaker: String,
    #[serde(default)]
    pub persona: String,
    #[serde(default)]
    pub status: String,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Keyframe {
    pub id: String,
    pub time: f64,
    pub title: String,
    pub direction: String,
    pub background: String,
    #[cfg_attr(feature = "schema", schemars(with = "Vec<LayerWireSchema>"))]
    pub layers: Vec<Layer>,
    pub strokes: Vec<Stroke>,
    pub review_status: ReviewStatus,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewStatus {
    Unreviewed,
    Approved,
    ChangesRequested,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Stroke {
    pub points: Vec<[f64; 2]>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Layer {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub opacity: f64,
    pub hidden: bool,
    pub label: String,
    pub kind: LayerKind,
    pub extra: Map<String, Value>,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LayerKind {
    Image {
        src: String,
        fit: Fit,
        crop: Option<Rect>,
    },
    Text {
        text: String,
        font_size: f64,
        weight: String,
        align: String,
        color: String,
    },
    Solid {
        fill: String,
    },
    #[serde(other)]
    Box,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    Contain,
    Cover,
    Fill,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// JSON-schema-only view of the flattened layer wire format.
#[cfg(feature = "schema")]
#[derive(JsonSchema)]
pub struct LayerWireSchema {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[schemars(default = "default_opacity")]
    pub opacity: f64,
    pub hidden: bool,
    pub label: String,
    #[serde(rename = "type")]
    pub layer_type: LayerTypeSchema,
    pub src: Option<String>,
    pub fit: Option<Fit>,
    pub crop: Option<Rect>,
    pub text: Option<String>,
    pub font_size: Option<f64>,
    pub weight: Option<String>,
    pub align: Option<String>,
    pub color: Option<String>,
    pub fill: Option<String>,
}

#[cfg(feature = "schema")]
#[derive(JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LayerTypeSchema {
    Image,
    Text,
    Solid,
    Box,
}

/// Fields accepted by a `set_layer` patch.
#[cfg(feature = "schema")]
#[derive(JsonSchema)]
pub struct LayerPatchSchema {
    pub id: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub opacity: Option<f64>,
    pub hidden: Option<bool>,
    pub label: Option<String>,
    #[serde(rename = "type")]
    pub layer_type: Option<LayerTypeSchema>,
    pub src: Option<String>,
    pub fit: Option<Fit>,
    pub crop: Option<Rect>,
    pub text: Option<String>,
    pub font_size: Option<f64>,
    pub weight: Option<String>,
    pub align: Option<String>,
    pub color: Option<String>,
    pub fill: Option<String>,
}

#[cfg(feature = "schema")]
#[derive(JsonSchema)]
pub struct OccurrenceWireSchema {
    pub id: String,
    pub scene_id: Option<String>,
    pub take_id: Option<String>,
    pub cut_id: Option<String>,
    pub in_frame: u64,
    pub out_frame: Option<u64>,
    pub timing: Timing,
    pub slot_frames: u64,
}

#[derive(Deserialize)]
struct LayerWire {
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    #[serde(default = "default_opacity")]
    opacity: f64,
    hidden: bool,
    label: String,
    #[serde(flatten)]
    fields: Map<String, Value>,
}

#[derive(Deserialize)]
struct ImageFields {
    src: String,
    fit: Fit,
    #[serde(default)]
    crop: Option<Rect>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Deserialize)]
struct TextFieldsLayer {
    text: String,
    font_size: f64,
    weight: String,
    align: String,
    color: String,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Deserialize)]
struct SolidFields {
    fill: String,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

fn default_opacity() -> f64 {
    1.0
}

impl<'de> Deserialize<'de> for Layer {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let LayerWire {
            id,
            x,
            y,
            width,
            height,
            opacity,
            hidden,
            label,
            mut fields,
        } = LayerWire::deserialize(deserializer)?;
        let layer_type = fields
            .remove("type")
            .ok_or_else(|| serde::de::Error::missing_field("type"))?;
        let (kind, extra) = match layer_type.as_str() {
            Some("image") => {
                let fields: ImageFields = parse_layer_fields(&fields, "image")?;
                (
                    LayerKind::Image {
                        src: fields.src,
                        fit: fields.fit,
                        crop: fields.crop,
                    },
                    fields.extra,
                )
            }
            Some("text") => {
                let fields: TextFieldsLayer = parse_layer_fields(&fields, "text")?;
                (
                    LayerKind::Text {
                        text: fields.text,
                        font_size: fields.font_size,
                        weight: fields.weight,
                        align: fields.align,
                        color: fields.color,
                    },
                    fields.extra,
                )
            }
            Some("solid") => {
                let fields: SolidFields = parse_layer_fields(&fields, "solid")?;
                (LayerKind::Solid { fill: fields.fill }, fields.extra)
            }
            _ => {
                fields.insert("type".into(), layer_type);
                (LayerKind::Box, fields)
            }
        };

        Ok(Self {
            id,
            x,
            y,
            width,
            height,
            opacity,
            hidden,
            label,
            kind,
            extra,
        })
    }
}

fn parse_layer_fields<T, E>(fields: &Map<String, Value>, type_name: &str) -> Result<T, E>
where
    T: DeserializeOwned,
    E: serde::de::Error,
{
    serde_json::from_value(Value::Object(fields.clone()))
        .map_err(|error| E::custom(format!("invalid {type_name} layer: {error}")))
}

impl Serialize for Layer {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut fields = self.extra.clone();
        fields.insert("id".into(), Value::String(self.id.clone()));
        fields.insert("x".into(), number(self.x)?);
        fields.insert("y".into(), number(self.y)?);
        fields.insert("width".into(), number(self.width)?);
        fields.insert("height".into(), number(self.height)?);
        fields.insert("opacity".into(), number(self.opacity)?);
        fields.insert("hidden".into(), Value::Bool(self.hidden));
        fields.insert("label".into(), Value::String(self.label.clone()));

        match &self.kind {
            LayerKind::Image { src, fit, crop } => {
                fields.insert("type".into(), Value::String("image".into()));
                fields.insert("src".into(), Value::String(src.clone()));
                fields.insert(
                    "fit".into(),
                    serde_json::to_value(fit).map_err(serde::ser::Error::custom)?,
                );
                fields.insert(
                    "crop".into(),
                    serde_json::to_value(crop).map_err(serde::ser::Error::custom)?,
                );
            }
            LayerKind::Text {
                text,
                font_size,
                weight,
                align,
                color,
            } => {
                fields.insert("type".into(), Value::String("text".into()));
                fields.insert("text".into(), Value::String(text.clone()));
                fields.insert("font_size".into(), number(*font_size)?);
                fields.insert("weight".into(), Value::String(weight.clone()));
                fields.insert("align".into(), Value::String(align.clone()));
                fields.insert("color".into(), Value::String(color.clone()));
            }
            LayerKind::Solid { fill } => {
                fields.insert("type".into(), Value::String("solid".into()));
                fields.insert("fill".into(), Value::String(fill.clone()));
            }
            LayerKind::Box => {}
        }
        fields.serialize(serializer)
    }
}

fn number<E: serde::ser::Error>(value: f64) -> Result<Value, E> {
    serde_json::Number::from_f64(value)
        .map(Value::Number)
        .ok_or_else(|| E::custom("layer geometry must be finite"))
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Cut {
    pub id: String,
    pub name: String,
    pub items: Vec<Occurrence>,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Occurrence {
    pub id: String,
    #[serde(flatten)]
    pub source: Source,
    pub in_frame: u64,
    pub out_frame: Option<u64>,
    pub timing: Timing,
    pub slot_frames: u64,
}

#[derive(Deserialize)]
struct OccurrenceWire {
    id: String,
    #[serde(default)]
    scene_id: Option<String>,
    #[serde(default)]
    take_id: Option<String>,
    #[serde(default)]
    cut_id: Option<String>,
    in_frame: u64,
    out_frame: Option<u64>,
    timing: Timing,
    slot_frames: u64,
}

impl<'de> Deserialize<'de> for Occurrence {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let OccurrenceWire {
            id,
            scene_id,
            take_id,
            cut_id,
            in_frame,
            out_frame,
            timing,
            slot_frames,
        } = OccurrenceWire::deserialize(deserializer)?;
        let source = match (scene_id, take_id, cut_id) {
            (Some(scene_id), Some(take_id), None) => Source::Scene { scene_id, take_id },
            (None, None, Some(cut_id)) => Source::Cut { cut_id },
            _ => {
                return Err(serde::de::Error::custom(
                    "occurrence source must be exactly scene_id + take_id or cut_id",
                ));
            }
        };

        Ok(Self {
            id,
            source,
            in_frame,
            out_frame,
            timing,
            slot_frames,
        })
    }
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(untagged)]
pub enum Source {
    Scene { scene_id: String, take_id: String },
    Cut { cut_id: String },
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Timing {
    Ripple,
    Locked,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Sticky {
    pub id: String,
    pub text: String,
    pub color: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub author: Author,
    pub kind: StickyKind,
    pub pinned_to: Pin,
    pub created: String,
    pub resolved: bool,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "who", rename_all = "lowercase")]
pub enum Author {
    Human,
    Agent { name: String },
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum StickyKind {
    Note,
    Direction,
    Todo,
    Question,
    Answer,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "to", rename_all = "lowercase")]
pub enum Pin {
    None,
    Scene {
        id: String,
    },
    Occurrence {
        cut: String,
        id: String,
    },
    Keyframe {
        scene: String,
        take: String,
        id: String,
    },
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Layout {
    pub positions: BTreeMap<String, Position>,
    pub viewport: Viewport,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Viewport {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}
