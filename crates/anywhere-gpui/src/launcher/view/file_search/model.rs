use anywhere_protocol::FileSearchFilter;

#[derive(Clone, Debug, Default)]
pub struct FileSearchPageModel {
    pub filter: FileSearchFilter,
    pub browsing: bool,
    pub page_generation: u64,
    pub page_in_flight: bool,
    pub advance_from: Option<String>,
    pub space_edit: Option<(String, usize)>,
}

impl FileSearchPageModel {
    pub fn cancel_page(&mut self) {
        self.page_generation = self.page_generation.wrapping_add(1);
        self.page_in_flight = false;
        self.advance_from = None;
    }

    pub fn next_filter(&mut self) {
        self.filter = match self.filter {
            FileSearchFilter::All => FileSearchFilter::Files,
            FileSearchFilter::Files => FileSearchFilter::Folders,
            FileSearchFilter::Folders => FileSearchFilter::Documents,
            FileSearchFilter::Documents => FileSearchFilter::Pdf,
            FileSearchFilter::Pdf => FileSearchFilter::Images,
            FileSearchFilter::Images => FileSearchFilter::Audio,
            FileSearchFilter::Audio => FileSearchFilter::Video,
            FileSearchFilter::Video => FileSearchFilter::Archives,
            FileSearchFilter::Archives => FileSearchFilter::Code,
            FileSearchFilter::Code => FileSearchFilter::All,
        };
    }

    pub fn previous_filter(&mut self) {
        self.filter = match self.filter {
            FileSearchFilter::All => FileSearchFilter::Code,
            FileSearchFilter::Files => FileSearchFilter::All,
            FileSearchFilter::Folders => FileSearchFilter::Files,
            FileSearchFilter::Documents => FileSearchFilter::Folders,
            FileSearchFilter::Pdf => FileSearchFilter::Documents,
            FileSearchFilter::Images => FileSearchFilter::Pdf,
            FileSearchFilter::Audio => FileSearchFilter::Images,
            FileSearchFilter::Video => FileSearchFilter::Audio,
            FileSearchFilter::Archives => FileSearchFilter::Video,
            FileSearchFilter::Code => FileSearchFilter::Archives,
        };
    }

    pub fn label(&self, locale: crate::l10n::Locale) -> String {
        use crate::l10n;
        match self.filter {
            FileSearchFilter::All => l10n::all_types(locale),
            FileSearchFilter::Files => l10n::files(locale),
            FileSearchFilter::Folders => l10n::folders(locale),
            FileSearchFilter::Documents => l10n::documents(locale),
            FileSearchFilter::Pdf => l10n::pdf(locale),
            FileSearchFilter::Images => l10n::images(locale),
            FileSearchFilter::Audio => l10n::audio(locale),
            FileSearchFilter::Video => l10n::video(locale),
            FileSearchFilter::Archives => l10n::archives(locale),
            FileSearchFilter::Code => l10n::code(locale),
        }
    }
}
