use scpi::tree::prelude::ResponseData;

pub struct RawResponse<'a>(pub &'a [u8]);

impl ResponseData for RawResponse<'_> {
    fn format_response_data(
        &self,
        formatter: &mut dyn scpi::tree::prelude::Formatter,
    ) -> scpi::error::Result<()> {
        formatter.push_str(self.0)
    }
}
