// Pure-data bottom of the browser pipeline, with zero I/O dependencies:
//
//   html → dom   (HTML5 parser → arena tree)
//   url          (Url + NetworkError)
//   resource     (LoadedImage data + decode_image; the loaders live in mb-page)
//   profile      (MB_PROFILE spans)
//
// CSS parsing, the cascade and selector matching live one crate up in
// mb-style (round 5.5 split — nothing here reads CSS).
pub mod dom;
pub mod html;
pub mod profile;
pub mod resource;
pub mod url;
