//! Composição de fundo geométrica do tema Mondrian.

use wasm_bindgen::JsValue;
use web_sys::CanvasRenderingContext2d;

const PAPER: &str = "#f4f1e8";
const BLACK: &str = "#111111";
const RED: &str = "#d62828";
const YELLOW: &str = "#f2c14e";
const BLUE: &str = "#215fa7";

/// Desenha uma composição fixa à viewport, atrás do canvas de janelas.
pub fn draw(context: &CanvasRenderingContext2d, width: f64, height: f64) -> Result<(), JsValue> {
    context.clear_rect(0.0, 0.0, width, height);
    context.set_fill_style_str(PAPER);
    context.fill_rect(0.0, 0.0, width, height);

    if width <= 0.0 || height <= 0.0 {
        return Ok(());
    }

    // Grade assimétrica e adaptável, inspirada nas composições de Mondrian.
    let x1 = width * 0.19;
    let x2 = width * 0.57;
    let x3 = width * 0.82;
    let y1 = height * 0.21;
    let y2 = height * 0.52;
    let y3 = height * 0.79;

    context.set_fill_style_str(RED);
    context.fill_rect(0.0, 0.0, x1, y1);
    context.set_fill_style_str(YELLOW);
    context.fill_rect(x1, y1, x2 - x1, y2 - y1);
    // Um bloco por célula da grade: nenhuma linha preta corta a cor ao meio.
    context.set_fill_style_str(BLUE);
    context.fill_rect(x3, y2, width - x3, y3 - y2);
    context.set_fill_style_str(YELLOW);
    context.fill_rect(0.0, y2, x1, y3 - y2);
    context.set_fill_style_str(RED);
    context.fill_rect(x3, 0.0, width - x3, y1);

    let line_width = (width.min(height) * 0.006).clamp(3.0, 9.0);
    context.set_stroke_style_str(BLACK);
    context.set_line_width(line_width);
    context.begin_path();
    for x in [x1, x2, x3] {
        context.move_to(x, 0.0);
        context.line_to(x, height);
    }
    for y in [y1, y2, y3] {
        context.move_to(0.0, y);
        context.line_to(width, y);
    }
    context.stroke();
    Ok(())
}
