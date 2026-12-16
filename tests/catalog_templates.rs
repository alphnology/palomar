//! Catalog, single-product, multi-product and carousel templates, following Meta's
//! creation and send examples. Products come from the catalog linked to the account.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

const WABA_ID: &str = "1000000000000101";
const PHONE: &str = "1000000000000201";
const CATALOG: &str = "1000000000000301";
const USER: &str = "15551230001";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\ncard-image";

#[derive(Debug)]
struct FixedClock;
impl Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_700_000_000
    }
}
fn application() -> Router {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--no-auto-review-templates"]);
    router(AppState::with_clock(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
    ))
}
async fn respond(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(path)
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    respond(app, request).await
}
async fn tick() {
    for _ in 0..3 {
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
}
/// Meta's two upload steps, returning the file handle for a card header example.
async fn handle(app: &Router) -> String {
    let path = format!(
        "/v26.0/1000000000000001/uploads?file_name=card&file_length={}&file_type=image/png",
        PNG.len()
    );
    let session = call(app, Method::POST, &path, None).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/v26.0/{session}"))
        .header("authorization", "OAuth EMULATOR_TOKEN")
        .header("file_offset", "0")
        .body(Body::from(PNG.to_vec()))
        .unwrap();
    respond(app, request).await.1["h"]
        .as_str()
        .unwrap()
        .to_owned()
}
/// Upload sendable media for the seeded business number.
async fn media(app: &Router) -> String {
    let mut body = b"--media\r\nContent-Disposition: form-data; name=\"messaging_product\"\r\n\r\nwhatsapp\r\n--media\r\nContent-Disposition: form-data; name=\"file\"; filename=\"card.png\"\r\nContent-Type: image/png\r\n\r\n".to_vec();
    body.extend_from_slice(PNG);
    body.extend_from_slice(b"\r\n--media--\r\n");
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/v26.0/{PHONE}/media"))
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "multipart/form-data; boundary=media")
        .body(Body::from(body))
        .unwrap();
    let (status, value) = respond(app, request).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["id"].as_str().unwrap().to_owned()
}
fn template(name: &str, components: &Value) -> Value {
    json!({"name":name,"language":"en_US","category":"MARKETING","components":components})
}
async fn create(app: &Router, waba: &str, body: Value) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/v26.0/{waba}/message_templates"),
        Some(body),
    )
    .await
}
/// Creates and approves a template on a WABA.
async fn approved_on(app: &Router, waba: &str, body: Value) {
    let (status, created) = create(app, waba, body).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let review = format!(
        "/_palomar/templates/{}/review",
        created["id"].as_str().unwrap()
    );
    let (status, reviewed) = call(
        app,
        Method::POST,
        &review,
        Some(json!({"status":"APPROVED"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reviewed}");
}
async fn approved(app: &Router, body: Value) {
    approved_on(app, WABA_ID, body).await;
}
async fn refused(app: &Router, body: Value) -> Value {
    let (status, value) = create(app, WABA_ID, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    value["error"].clone()
}
async fn send_from(
    app: &Router,
    phone: &str,
    name: &str,
    components: &Value,
) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/v26.0/{phone}/messages"),
        Some(json!({"messaging_product":"whatsapp","recipient_type":"individual","to":USER,"type":"template","template":{"name":name,"language":{"code":"en_US"},"components":components}})),
    )
    .await
}
/// Sends a template, lets it reach the user, and returns the stored template.
async fn delivered(app: &Router, name: &str, components: &Value) -> (String, Value) {
    let (status, value) = send_from(app, PHONE, name, components).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    tick().await;
    let id = value["messages"][0]["id"].as_str().unwrap().to_owned();
    let message = call(app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == id.as_str())
        .cloned()
        .unwrap();
    (id, message["template"].clone())
}
async fn send_error(app: &Router, name: &str, components: &Value) -> Value {
    let (status, value) = send_from(app, PHONE, name, components).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    value["error"].clone()
}
const UNLINKED: &str =
    "catalog_id must be the catalog connected to this WhatsApp Business Account.";

#[tokio::test(start_paused = true)]
async fn catalog_templates_open_the_linked_catalog() {
    let app = application();
    // Meta's example request.
    let components = json!([
        {"type":"BODY","text":"Now shop for your favorite products right here on WhatsApp! Get Rs {{1}} off on all orders above {{2}}Rs! Valid for your first {{3}} orders placed on WhatsApp!","example":{"body_text":[["100","400","3"]]}},
        {"type":"FOOTER","text":"Best grocery deals on WhatsApp!"},
        {"type":"BUTTONS","buttons":[{"type":"CATALOG","text":"View catalog"}]}
    ]);
    approved(&app, template("intro_catalog_offer", &components)).await;
    let body = json!({"type":"body","parameters":[{"type":"text","text":"100"},{"type":"text","text":"400"},{"type":"text","text":"3"}]});
    let thumbnail = json!([body, {"type":"button","sub_type":"CATALOG","index":0,"parameters":[{"type":"action","action":{"thumbnail_product_retailer_id":"2lc20305pt"}}]}]);
    let (_, sent) = delivered(&app, "intro_catalog_offer", &thumbnail).await;
    assert_eq!(
        sent["buttons"],
        json!([{"type":"catalog","text":"View catalog","thumbnail_product_retailer_id":"2lc20305pt"}])
    );
    // Without parameters WhatsApp shows the catalog's first product.
    let (_, sent) = delivered(&app, "intro_catalog_offer", &json!([body])).await;
    assert_eq!(
        sent["buttons"],
        json!([{"type":"catalog","text":"View catalog"}])
    );
    for wrong in [
        json!([body, {"type":"button","sub_type":"CATALOG","index":0,"parameters":[{"type":"action","action":{"flow_token":"x"}}]}]),
        json!([body, {"type":"button","sub_type":"CATALOG","index":0,"parameters":[{"type":"action","action":{"thumbnail_product_retailer_id":" "}}]}]),
        json!([body, {"type":"button","sub_type":"mpm","index":0,"parameters":[]}]),
    ] {
        assert_eq!(
            send_error(&app, "intro_catalog_offer", &wrong).await["code"],
            132_012,
            "{wrong}"
        );
    }

    // Meta: catalog templates are MARKETING, have no header, and the button stands alone.
    let mut utility = template("catalog_utility", &components);
    utility["category"] = json!("UTILITY");
    assert_eq!(refused(&app, utility).await["code"], 131_009);
    let headed = template(
        "catalog_header",
        &json!([
            {"type":"HEADER","format":"TEXT","text":"Shop"},
            {"type":"BODY","text":"Shop now"},
            {"type":"BUTTONS","buttons":[{"type":"CATALOG","text":"View catalog"}]}
        ]),
    );
    refused(&app, headed).await;
    let crowded = template(
        "catalog_crowded",
        &json!([
            {"type":"BODY","text":"Shop now"},
            {"type":"BUTTONS","buttons":[{"type":"CATALOG","text":"View catalog"},{"type":"QUICK_REPLY","text":"Stop"}]}
        ]),
    );
    refused(&app, crowded).await;

    // A WABA without a linked catalog cannot send one.
    let waba = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"No catalog"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let phone = call(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"waba_id":waba,"display_phone_number":"15559900001","verified_name":"No catalog"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, value) = call(
        &app,
        Method::POST,
        &format!("/v26.0/{phone}/register"),
        Some(json!({"messaging_product":"whatsapp","pin":"123456"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    approved_on(&app, &waba, template("intro_catalog_offer", &components)).await;
    let (status, value) = send_from(&app, &phone, "intro_catalog_offer", &json!([body])).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert_eq!(value["error"]["code"], 131_009);
    assert_eq!(value["error"]["error_data"]["details"], UNLINKED);
}

#[tokio::test(start_paused = true)]
#[allow(
    clippy::too_many_lines,
    reason = "One scenario: Meta's example, then the send and creation rules."
)]
async fn single_product_templates_take_the_product_when_sending() {
    let app = application();
    // Meta's named-parameter example, in lowercase as the page spells it.
    approved(&app, json!({"name":"spm_template_named_params","language":"en_US","category":"marketing","parameter_format":"named","components":[
        {"type":"header","format":"product"},
        {"type":"body","text":"Use code {{code}} to get {{percent}} off our newest succulent!","example":{"body_text_named_params":[{"param_name":"code","example":"15OFF"},{"param_name":"percent","example":"15%"}]}},
        {"type":"footer","text":"Offer ends September 22, 2024"},
        {"type":"buttons","buttons":[{"type":"spm","text":"View"}]}
    ]})).await;
    let read = call(
        &app,
        Method::GET,
        &format!("/v26.0/{WABA_ID}/message_templates?name=spm_template_named_params"),
        None,
    )
    .await
    .1;
    let stored = &read["data"][0]["components"];
    assert_eq!(stored[0], json!({"type":"HEADER","format":"PRODUCT"}));
    assert_eq!(stored[3]["buttons"], json!([{"type":"SPM","text":"View"}]));

    let product = |catalog: &str| json!({"type":"header","parameters":[{"type":"product","product":{"product_retailer_id":"nqryix03ez","catalog_id":catalog}}]});
    let body = json!({"type":"body","parameters":[{"type":"text","parameter_name":"code","text":"10OFF"},{"type":"text","parameter_name":"percent","text":"10%"}]});
    let (_, sent) = delivered(
        &app,
        "spm_template_named_params",
        &json!([product(CATALOG), body]),
    )
    .await;
    assert_eq!(
        sent["header_attachment"],
        json!({"type":"product","product":{"product_retailer_id":"nqryix03ez","catalog_id":CATALOG}})
    );
    assert_eq!(sent["buttons"], json!([{"type":"spm","text":"View"}]));
    assert_eq!(sent["footer"], "Offer ends September 22, 2024");

    assert_eq!(
        send_error(&app, "spm_template_named_params", &json!([body])).await["code"],
        132_000
    );
    let error = send_error(
        &app,
        "spm_template_named_params",
        &json!([product("999"), body]),
    )
    .await;
    assert_eq!(
        (
            error["code"].clone(),
            error["error_data"]["details"].clone()
        ),
        (json!(131_009), json!(UNLINKED))
    );
    let image = json!({"type":"header","parameters":[{"type":"image","image":{"link":"https://example.com/a.png"}}]});
    assert_eq!(
        send_error(&app, "spm_template_named_params", &json!([image, body])).await["code"],
        132_012
    );

    // Meta: the body holds 160 characters, and the PRODUCT header and SPM button go together.
    let spm = |body: &str, header: Value, buttons: Value| {
        template(
            "spm_rules",
            &json!([header, {"type":"body","text":body}, {"type":"buttons","buttons":buttons}]),
        )
    };
    let header = json!({"type":"header","format":"product"});
    let view = json!([{"type":"spm","text":"View"}]);
    refused(&app, spm(&"a".repeat(161), header.clone(), view.clone())).await;
    refused(
        &app,
        spm(
            "Hi",
            json!({"type":"header","format":"text","text":"Hi"}),
            view.clone(),
        ),
    )
    .await;
    refused(
        &app,
        spm(
            "Hi",
            header.clone(),
            json!([{"type":"quick_reply","text":"Hi"}]),
        ),
    )
    .await;
    refused(
        &app,
        spm(
            "Hi",
            json!({"type":"header","format":"product","example":{"header_handle":["4::x"]}}),
            view,
        ),
    )
    .await;
    let (status, value) = create(
        &app,
        WABA_ID,
        spm(
            &"a".repeat(160),
            header,
            json!([{"type":"spm","text":"View"}]),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
}

#[tokio::test(start_paused = true)]
async fn multi_product_templates_list_their_sections_when_sending() {
    let app = application();
    approved(&app, template("abandoned_cart", &json!([
        {"type":"HEADER","format":"TEXT","text":"Forget something, {{1}}?","example":{"header_text":["Pablo"]}},
        {"type":"BODY","text":"Looks like you left these items in your cart, still interested? Use code {{1}} to get 10% off!","example":{"body_text":[["10OFF"]]}},
        {"type":"FOOTER","text":"Lucky Shrub, 1 Hacker Way, Menlo Park, CA 94025"},
        {"type":"BUTTONS","buttons":[{"type":"MPM","text":"View items"}]}
    ]))).await;
    let text = json!([
        {"type":"header","parameters":[{"type":"text","text":"Pablo"}]},
        {"type":"body","parameters":[{"type":"text","text":"10OFF"}]}
    ]);
    let with = |action: Value| {
        let mut components = text.clone();
        components.as_array_mut().unwrap().push(json!({"type":"button","sub_type":"mpm","index":0,"parameters":[{"type":"action","action":action}]}));
        components
    };
    let sections = json!([
        {"title":"Popular Bundles","product_items":[{"product_retailer_id":"2lc20305pt"},{"product_retailer_id":"nqryix03ez"}]},
        {"title":"Premium Succulents","product_items":[{"product_retailer_id":"vrpj01fvwp"}]}
    ]);
    let (_, sent) = delivered(
        &app,
        "abandoned_cart",
        &with(json!({"thumbnail_product_retailer_id":"2lc20305pt","sections":sections})),
    )
    .await;
    assert_eq!(sent["header"], "Forget something, Pablo?");
    assert_eq!(
        sent["buttons"],
        json!([{"type":"mpm","text":"View items","thumbnail_product_retailer_id":"2lc20305pt","sections":sections}])
    );

    assert_eq!(
        send_error(&app, "abandoned_cart", &text).await["code"],
        132_000
    );
    let many: Vec<Value> = (0..31)
        .map(|n| json!({"product_retailer_id":format!("sku{n}")}))
        .collect();
    for wrong in [
        json!({"sections":sections}),
        json!({"thumbnail_product_retailer_id":"2lc20305pt","sections":[{"title":"All","product_items":many}]}),
        json!({"thumbnail_product_retailer_id":"2lc20305pt","sections":[{"product_items":[{"product_retailer_id":"a"}]},{"title":"B","product_items":[{"product_retailer_id":"b"}]}]}),
        json!({"thumbnail_product_retailer_id":"2lc20305pt","sections":[{"title":"A title of twenty-five ch","product_items":[{"product_retailer_id":"a"}]}]}),
        json!({"thumbnail_product_retailer_id":"2lc20305pt","sections":[]}),
    ] {
        assert_eq!(
            send_error(&app, "abandoned_cart", &with(wrong.clone())).await["code"],
            132_012,
            "{wrong}"
        );
    }
    // A single untitled section is accepted, as in a free-form product list.
    delivered(&app, "abandoned_cart", &with(json!({"thumbnail_product_retailer_id":"a","sections":[{"product_items":[{"product_retailer_id":"a"}]}]}))).await;

    // Meta: an MPM template has a TEXT header.
    refused(
        &app,
        template(
            "mpm_no_header",
            &json!([
                {"type":"BODY","text":"Hi"},
                {"type":"BUTTONS","buttons":[{"type":"MPM","text":"View items"}]}
            ]),
        ),
    )
    .await;
}

fn media_card(handle: &str, body: Option<&str>) -> Value {
    let mut components =
        vec![json!({"type":"header","format":"image","example":{"header_handle":[handle]}})];
    if let Some(body) = body {
        components.push(json!({"type":"body","text":body,"example":{"body_text":[["Aloe"]]}}));
    }
    components.push(json!({"type":"buttons","buttons":[
        {"type":"quick_reply","text":"Send me more like this!"},
        {"type":"url","text":"Shop","url":"https://www.luckyshrub.com/rare-succulents/{{1}}","example":["BUDDHA"]}
    ]}));
    json!({"components":components})
}
fn carousel(name: &str, cards: &[Value]) -> Value {
    template(
        name,
        &json!([
            {"type":"body","text":"Rare succulents for sale! {{1}}, add these unique plants to your collection.","example":{"body_text":[["Pablo"]]}},
            {"type":"carousel","cards":cards}
        ]),
    )
}

#[tokio::test(start_paused = true)]
#[allow(
    clippy::too_many_lines,
    reason = "One scenario: creation rules, then the send and a tap."
)]
async fn media_card_carousels_send_every_defined_card() {
    let app = application();
    let handle = handle(&app).await;
    let card = |body| media_card(&handle, body);
    approved(
        &app,
        carousel(
            "carousel_template_media_cards_v1",
            &[card(Some("Our {{1}} is back")), card(Some("Meet {{1}}"))],
        ),
    )
    .await;
    let read = call(
        &app,
        Method::GET,
        &format!("/v26.0/{WABA_ID}/message_templates?name=carousel_template_media_cards_v1"),
        None,
    )
    .await
    .1;
    assert_eq!(read["data"][0]["components"][1]["type"], "CAROUSEL");
    assert_eq!(
        read["data"][0]["components"][1]["cards"][0]["components"][0]["format"],
        "IMAGE"
    );

    let image = media(&app).await;
    let sent_card = |index: usize, plant: &str| {
        json!({"card_index":index,"components":[
            {"type":"header","parameters":[{"type":"image","image":{"id":image}}]},
            {"type":"body","parameters":[{"type":"text","text":plant}]},
            {"type":"button","sub_type":"quick_reply","index":0,"parameters":[{"type":"payload","payload":format!("more-{plant}")}]},
            {"type":"button","sub_type":"url","index":1,"parameters":[{"type":"text","text":plant.to_lowercase()}]}
        ]})
    };
    let body = json!({"type":"body","parameters":[{"type":"text","text":"Pablo"}]});
    // Cards may arrive in any order; they are kept in card_index order.
    let components = json!([body, {"type":"carousel","cards":[sent_card(1, "Echeveria"), sent_card(0, "Aloe")]}]);
    let (message_id, sent) = delivered(&app, "carousel_template_media_cards_v1", &components).await;
    let cards = sent["carousel"].as_array().unwrap();
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0]["card_index"], 0);
    assert_eq!(cards[0]["body"], "Our Aloe is back");
    assert_eq!(cards[1]["body"], "Meet Echeveria");
    assert_eq!(cards[0]["header"]["type"], "media");
    assert_eq!(
        cards[1]["buttons"],
        json!([
            {"type":"quick_reply","text":"Send me more like this!","payload":"more-Echeveria"},
            {"type":"url","text":"Shop","url":"https://www.luckyshrub.com/rare-succulents/echeveria"}
        ])
    );
    // A card's quick reply reports the same button reply as a template button.
    let (status, value) = call(
        &app,
        Method::POST,
        &format!("/_palomar/sessions/{USER}/messages"),
        Some(json!({"phone_number_id":PHONE,"type":"button","button":{"payload":"more-Aloe","text":"Send me more like this!"},"context":{"message_id":message_id}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let (status, value) = call(
        &app,
        Method::POST,
        &format!("/_palomar/sessions/{USER}/messages"),
        Some(json!({"phone_number_id":PHONE,"type":"button","button":{"payload":"other","text":"Send me more like this!"},"context":{"message_id":message_id}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");

    // Meta: a send carries exactly the defined cards, each card_index once.
    let carousel_send = |cards: Vec<Value>| json!([body, {"type":"carousel","cards":cards}]);
    let name = "carousel_template_media_cards_v1";
    assert_eq!(
        send_error(&app, name, &carousel_send(vec![sent_card(0, "Aloe")])).await["code"],
        132_000
    );
    assert_eq!(
        send_error(&app, name, &json!([body])).await["code"],
        132_000
    );
    assert_eq!(
        send_error(
            &app,
            name,
            &carousel_send(vec![sent_card(0, "Aloe"), sent_card(0, "Aloe")])
        )
        .await["code"],
        132_012
    );
    assert_eq!(
        send_error(
            &app,
            name,
            &carousel_send(vec![sent_card(0, "Aloe"), sent_card(2, "Aloe")])
        )
        .await["code"],
        132_012
    );
    let mut headless = sent_card(1, "Aloe");
    headless["components"].as_array_mut().unwrap().remove(0);
    assert_eq!(
        send_error(
            &app,
            name,
            &carousel_send(vec![sent_card(0, "Aloe"), headless])
        )
        .await["code"],
        132_000
    );
    let mut long = sent_card(1, &"a".repeat(160));
    long["components"][3]["parameters"][0]["text"] = json!("a");
    assert_eq!(
        send_error(&app, name, &carousel_send(vec![sent_card(0, "Aloe"), long])).await["code"],
        132_005
    );

    // Creation: 2 to 10 cards with the same components, a 160-character card body,
    // up to two buttons, a body and a carousel only, and MARKETING.
    let error = refused(&app, carousel("one_card", &[card(None)])).await;
    assert_eq!(error["code"], 131_009);
    refused(
        &app,
        carousel("eleven", &(0..11).map(|_| card(None)).collect::<Vec<_>>()),
    )
    .await;
    refused(
        &app,
        carousel("mixed", &[card(None), card(Some("Meet {{1}}"))]),
    )
    .await;
    let long_body = "a".repeat(161);
    refused(
        &app,
        carousel(
            "long_card",
            &[card(Some(&long_body)), card(Some(&long_body))],
        ),
    )
    .await;
    let mut three = card(None);
    three["components"][1]["buttons"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"phone_number","text":"Call","phone_number":"+15550051310"}));
    refused(&app, carousel("three_buttons", &[three.clone(), three])).await;
    let mut footer = carousel("with_footer", &[card(None), card(None)]);
    footer["components"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"footer","text":"Hi"}));
    refused(&app, footer).await;
    let mut utility = carousel("utility_cards", &[card(None), card(None)]);
    utility["category"] = json!("UTILITY");
    refused(&app, utility).await;
    let unknown = media_card("4::unknown", None);
    refused(
        &app,
        carousel("unknown_handle", &[unknown.clone(), unknown]),
    )
    .await;
    let video = json!({"components":[{"type":"header","format":"video","example":{"header_handle":[handle]}}]});
    refused(&app, carousel("wrong_handle", &[video.clone(), video])).await;
}

#[tokio::test(start_paused = true)]
async fn product_card_carousels_define_two_cards_and_send_up_to_ten() {
    let app = application();
    let view = json!({"components":[{"type":"header","format":"product"},{"type":"buttons","buttons":[{"type":"spm","text":"View"}]}]});
    approved(
        &app,
        carousel(
            "carousel_template_product_cards_v1",
            &[view.clone(), view.clone()],
        ),
    )
    .await;
    let product = |index: usize, catalog: &str| {
        json!({"card_index":index,"components":[
            {"type":"header","parameters":[{"type":"product","product":{"product_retailer_id":format!("sku{index}"),"catalog_id":catalog}}]}
        ]})
    };
    let body = json!({"type":"body","parameters":[{"type":"text","text":"Pablo"}]});
    let carousel_send = |cards: Vec<Value>| json!([body, {"type":"carousel","cards":cards}]);
    let name = "carousel_template_product_cards_v1";
    let (_, sent) = delivered(
        &app,
        name,
        &carousel_send((0..3).map(|n| product(n, CATALOG)).collect()),
    )
    .await;
    let cards = sent["carousel"].as_array().unwrap();
    assert_eq!(cards.len(), 3);
    assert_eq!(
        cards[2],
        json!({"card_index":2,"header":{"type":"product","product":{"product_retailer_id":"sku2","catalog_id":CATALOG}},"buttons":[{"type":"spm","text":"View"}]})
    );
    delivered(
        &app,
        name,
        &carousel_send((0..10).map(|n| product(n, CATALOG)).collect()),
    )
    .await;
    assert_eq!(
        send_error(&app, name, &carousel_send(vec![product(0, CATALOG)])).await["code"],
        132_000
    );
    assert_eq!(
        send_error(
            &app,
            name,
            &carousel_send((0..11).map(|n| product(n, CATALOG)).collect())
        )
        .await["code"],
        132_000
    );
    let error = send_error(
        &app,
        name,
        &carousel_send(vec![product(0, CATALOG), product(1, "999")]),
    )
    .await;
    assert_eq!(error["code"], 131_009);

    // URL buttons take their variable per card.
    let url = json!({"components":[{"type":"header","format":"product"},{"type":"buttons","buttons":[{"type":"url","text":"Buy now","url":"https://www.luckyshrub.com/rare-succulents/{{1}}","example":["BUDDHA"]}]}]});
    approved(&app, carousel("product_url_cards", &[url.clone(), url])).await;
    let card = |index: usize| {
        let mut card = product(index, CATALOG);
        card["components"].as_array_mut().unwrap().push(json!({"type":"button","sub_type":"url","index":0,"parameters":[{"type":"text","text":format!("plant{index}")}]}));
        card
    };
    let (_, sent) = delivered(
        &app,
        "product_url_cards",
        &carousel_send(vec![card(0), card(1)]),
    )
    .await;
    assert_eq!(
        sent["carousel"][1]["buttons"][0]["url"],
        "https://www.luckyshrub.com/rare-succulents/plant1"
    );

    // Meta: exactly two product cards, no card body, one SPM or URL button.
    refused(
        &app,
        carousel(
            "three_products",
            &[view.clone(), view.clone(), view.clone()],
        ),
    )
    .await;
    let bodied = json!({"components":[{"type":"header","format":"product"},{"type":"body","text":"Hi"},{"type":"buttons","buttons":[{"type":"spm","text":"View"}]}]});
    refused(&app, carousel("bodied_products", &[bodied.clone(), bodied])).await;
    let quick = json!({"components":[{"type":"header","format":"product"},{"type":"buttons","buttons":[{"type":"quick_reply","text":"More"}]}]});
    refused(&app, carousel("quick_products", &[quick.clone(), quick])).await;
}
