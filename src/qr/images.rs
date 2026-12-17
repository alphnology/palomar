//! On-demand, bounded QR rendering. Downloads recheck Graph credentials and phone
//! ownership; no access token or user-controlled text is embedded in SVG markup.

use std::fmt::Write as _;

use axum::{
    Extension,
    body::Body,
    extract::{Path, Request, State, rejection::PathRejection},
    http::{Method, header},
    response::{IntoResponse, Response},
};
use qrcode::{Color, QrCode};

use crate::{
    engine::EngineError,
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Png,
    Svg,
}
impl Format {
    pub(crate) fn parse(value: &str) -> Result<Self, EngineError> {
        match value {
            "PNG" => Ok(Self::Png),
            "SVG" => Ok(Self::Svg),
            _ => Err(EngineError::Parameter(
                "QR image format must be PNG or SVG.",
            )),
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Svg => "SVG",
        }
    }
    pub(crate) fn url(self, state: &AppState, qr: &crate::qr::QrCode) -> String {
        format!(
            "{}/_qr/{}/{}/{}",
            state.inner.config.base_url(),
            qr.phone_number_id,
            qr.code,
            self.name()
        )
    }
    fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Svg => "image/svg+xml",
        }
    }
}

pub(crate) async fn download(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<(String, String, String)>, PathRejection>,
    request: Request,
) -> Result<Response, GraphError> {
    let Path((phone, code, format)) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid QR image route."))?;
    let params = Params::parse(request, &trace).await?;
    state.authorize_graph(params.token(), &phone, &Method::GET, &trace)?;
    let format = Format::parse(&format).map_err(|error| GraphError::engine(&trace, error))?;
    let qr = state
        .inner
        .db
        .read()
        .qr_codes
        .get(&code)
        .filter(|qr| qr.phone_number_id == phone)
        .cloned()
        .ok_or_else(|| GraphError::missing(&trace))?;
    let bytes =
        render(&qr.deep_link_url, format).map_err(|error| GraphError::engine(&trace, error))?;
    Ok((
        [
            (header::CONTENT_TYPE, format.content_type()),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox",
            ),
        ],
        Body::from(bytes),
    )
        .into_response())
}

fn render(link: &str, format: Format) -> Result<Vec<u8>, EngineError> {
    const ERROR: EngineError = EngineError::Invalid("QR image could not be generated.");
    // Normal deep links are under 100 bytes, including legacy codes. Bound even
    // checkpoint-originated input before encoding; no request controls dimensions.
    if link.len() > 128 {
        return Err(ERROR);
    }
    let qr = QrCode::new(link.as_bytes()).map_err(|_| ERROR)?;
    let width = qr.width();
    let size = width + 8; // Four white modules on each side (the QR quiet zone).
    match format {
        Format::Svg => {
            let mut svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" width=\"{}\" height=\"{}\" shape-rendering=\"crispEdges\"><rect width=\"{size}\" height=\"{size}\" fill=\"white\"/>",
                size * 8,
                size * 8
            );
            for y in 0..width {
                for x in 0..width {
                    if qr[(x, y)] == Color::Dark {
                        write!(
                            svg,
                            "<rect x=\"{}\" y=\"{}\" width=\"1\" height=\"1\" fill=\"black\"/>",
                            x + 4,
                            y + 4
                        )
                        .map_err(|_| ERROR)?;
                    }
                }
            }
            svg.push_str("</svg>");
            Ok(svg.into_bytes())
        }
        Format::Png => {
            let pixels = size * 8;
            let mut data = vec![255u8; pixels * pixels];
            for y in 0..pixels {
                for x in 0..pixels {
                    if x / 8 >= 4
                        && y / 8 >= 4
                        && x / 8 < width + 4
                        && y / 8 < width + 4
                        && qr[(x / 8 - 4, y / 8 - 4)] == Color::Dark
                    {
                        data[y * pixels + x] = 0;
                    }
                }
            }
            let mut bytes = Vec::new();
            let dimension = u32::try_from(pixels).map_err(|_| ERROR)?;
            let mut encoder = png::Encoder::new(&mut bytes, dimension, dimension);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|_| ERROR)?;
            writer.write_image_data(&data).map_err(|_| ERROR)?;
            writer.finish().map_err(|_| ERROR)?;
            Ok(bytes)
        }
    }
}
