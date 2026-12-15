use bytes::Bytes;
use futures::TryStreamExt;
use http_range::HttpRange;
use rocket::Request;
use rocket::http::{ContentType, Status};
use rocket::response::{self, Responder, Response};
use std::io::{self, SeekFrom};
use std::path::Path;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::{ReaderStream, StreamReader};

pub struct Video {
    file: File,
    size: u64,
}

impl Video {
    pub async fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path).await?;
        let size = file.metadata().await?.len();
        Ok(Self { file, size })
    }
}

impl<'r> Responder<'r, 'static> for Video {
    fn respond_to(self, req: &'r Request<'_>) -> response::Result<'static> {
        let Self { mut file, size } = self;
        let mut response = Response::new();
        response.set_header(ContentType::MP4);
        response.set_raw_header("Accept-Ranges", "bytes");
        let Some(header) = req.headers().get_one("Range") else {
            response.set_raw_header("Content-Length", size.to_string());
            response.set_streamed_body(file.take(size));
            return Ok(response);
        };

        // Bound the number of seeks and avoid streaming overlapping data repeatedly.
        let mut ranges = HttpRange::parse(header, size).unwrap_or_default();
        ranges.sort_unstable_by_key(|range| range.start);
        if ranges.is_empty()
            || ranges.len() > 16
            || ranges.iter().any(|range| range.length == 0)
            || ranges
                .windows(2)
                .any(|pair| pair[0].start + pair[0].length > pair[1].start)
        {
            response.set_status(Status::RangeNotSatisfiable);
            response.set_raw_header("Content-Range", format!("bytes */{size}"));
            return Ok(response);
        }

        response.set_status(Status::PartialContent);
        let content_range = move |range: &HttpRange| {
            format!(
                "bytes {}-{}/{size}",
                range.start,
                range.start + range.length - 1
            )
        };
        let boundary = if let [range] = ranges.as_slice() {
            response.set_raw_header("Content-Length", range.length.to_string());
            response.set_raw_header("Content-Range", content_range(range));
            None
        } else {
            let id = uuid::Uuid::new_v4();
            response.set_raw_header(
                "Content-Type",
                format!("multipart/byteranges; boundary={id}"),
            );
            Some(id)
        };

        // Seek when Rocket polls the body, without blocking a runtime worker.
        let chunks = async_stream::try_stream! {
            for range in ranges {
                file.seek(SeekFrom::Start(range.start)).await?;
                if let Some(id) = boundary {
                    yield Bytes::from(format!("--{id}\r\nContent-Type: video/mp4\r\nContent-Range: {}\r\n\r\n",
                        content_range(&range)));
                }
                let mut part = (&mut file).take(range.length);
                let mut stream = ReaderStream::with_capacity(&mut part, 64 * 1024);
                while let Some(bytes) = stream.try_next().await? {
                    yield bytes;
                }
                if part.limit() != 0 {
                    Err(io::Error::from(io::ErrorKind::UnexpectedEof))?;
                }
                if boundary.is_some() {
                    yield Bytes::from_static(b"\r\n");
                }
            }
            if let Some(id) = boundary {
                yield Bytes::from(format!("--{id}--\r\n"));
            }
        };
        response.set_streamed_body(StreamReader::new(chunks.map_err(|e: io::Error| e)));
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rocket::{State, http::Header, local::asynchronous::Client};

    #[get("/video")]
    async fn video(path: &State<std::path::PathBuf>) -> io::Result<Video> {
        Video::open(path.inner()).await
    }

    #[rocket::async_test]
    async fn serves_full_partial_and_multipart_video() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"0123456789").unwrap();
        let client = Client::untracked(
            rocket::build()
                .manage(file.path().to_owned())
                .mount("/", routes![video]),
        )
        .await
        .unwrap();
        let response = client.get("/video").dispatch().await;
        assert_eq!(response.status(), Status::Ok);
        assert_eq!(response.headers().get_one("Accept-Ranges"), Some("bytes"));
        assert_eq!(response.into_bytes().await.unwrap(), b"0123456789");
        for (range, expected, body) in [
            ("bytes=2-4", "bytes 2-4/10", "234"),
            ("bytes=-2", "bytes 8-9/10", "89"),
            ("bytes=7-", "bytes 7-9/10", "789"),
        ] {
            let response = client
                .get("/video")
                .header(Header::new("Range", range))
                .dispatch()
                .await;
            assert_eq!(response.status(), Status::PartialContent);
            assert_eq!(response.headers().get_one("Content-Range"), Some(expected));
            assert_eq!(response.into_string().await.unwrap(), body);
        }
        let response = client
            .get("/video")
            .header(Header::new("Range", "bytes=0-1,8-9"))
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::PartialContent);
        let body = response.into_string().await.unwrap();
        assert!(body.contains("Content-Range: bytes 0-1/10\r\n\r\n01\r\n"));
        assert!(body.contains("Content-Range: bytes 8-9/10\r\n\r\n89\r\n"));
        for range in ["bytes=10-", "bytes=-0", "bytes=3-1"] {
            let response = client
                .get("/video")
                .header(Header::new("Range", range))
                .dispatch()
                .await;
            assert_eq!(response.status(), Status::RangeNotSatisfiable);
            assert_eq!(
                response.headers().get_one("Content-Range"),
                Some("bytes */10")
            );
        }
    }
}
