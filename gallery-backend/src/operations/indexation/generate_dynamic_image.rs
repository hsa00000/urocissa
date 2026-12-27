use anyhow::{Context, Result, bail};
use heifer::{Options, image_crate::HeifDecoder};
use image::DynamicImage;
use std::fs::read;
use std::path::Path;

pub fn decode_image(file_path: &Path) -> Result<DynamicImage> {
    let file_in_memory = read(file_path).context(format!(
        "failed to read file into memory: {}",
        file_path.display()
    ))?;

    let decoders = vec![image_crate_decoder, heif_decoder];

    for decoder in decoders {
        if let Ok(decoded_image) = decoder(&file_in_memory) {
            return Ok(decoded_image);
        }
    }

    bail!("all decoders failed for file: {}", file_path.display());
}

fn image_crate_decoder(file_in_memory: &[u8]) -> Result<DynamicImage> {
    let dynamic_image = image::load_from_memory(file_in_memory)
        .context("image crate failed to decode image from memory")?;
    Ok(dynamic_image)
}

/// HEIC, HEIF and AVIF. The rotation stored in the file is already applied to the pixels.
fn heif_decoder(file_in_memory: &[u8]) -> Result<DynamicImage> {
    let decoder = HeifDecoder::from_bytes(file_in_memory, &Options::default())
        .context("heifer failed to read image from memory")?;
    DynamicImage::from_decoder(decoder).context("heifer failed to decode image from memory")
}

#[cfg(test)]
mod tests {
    use super::decode_image;
    use crate::operations::indexation::{
        fix_orientation::fix_image_orientation, generate_exif::generate_exif_for_image_path,
    };
    use crate::public::structure::{
        abstract_data::AbstractData,
        image::{ImageCombined, ImageMetadata},
        object::{ObjectSchema, ObjectType},
    };
    use arrayvec::ArrayString;
    use std::path::Path;

    /// Both files hold a 128x64 image, red on the left and blue on the right, to be shown
    /// turned a quarter clockwise. The rotation is written twice, as phones do: in the
    /// container and in the EXIF data.
    #[test]
    fn heif_images_are_turned_once() {
        for name in ["rotated.heic", "rotated.avif"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/operations/indexation/testdata")
                .join(name);
            let hash = ArrayString::from(&"0".repeat(64)).unwrap();
            let mut data = AbstractData::Image(ImageCombined {
                object: ObjectSchema::new(hash, ObjectType::Image),
                metadata: ImageMetadata::new(hash, 0, 0, 0, "heic".to_owned()),
            });
            *data.exif_vec_mut().unwrap() = generate_exif_for_image_path(&path);
            assert_eq!(data.exif_vec().unwrap()["Make"], "Apple", "{name}");

            let mut image = decode_image(&path).unwrap();
            fix_image_orientation(&data, &mut image);

            assert_eq!((image.width(), image.height()), (64, 128), "{name}");
            let image = image.to_rgb8();
            let (top, bottom) = (image.get_pixel(32, 16), image.get_pixel(32, 112));
            assert!(top[0] > 200 && top[2] < 50, "{name}: top is {top:?}");
            assert!(
                bottom[2] > 200 && bottom[0] < 50,
                "{name}: bottom is {bottom:?}"
            );
        }
    }
}
