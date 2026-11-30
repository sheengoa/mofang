    use crate::db::{category_sql, is_resource_record};

    #[test]
    fn treats_only_resource_storage_mode_as_resource() {
        assert!(is_resource_record("resource"));
        assert!(!is_resource_record("database"));
    }

    #[test]
    fn resource_category_sql_filters_by_storage_mode() {
        let (filter, search_filter) = category_sql(&Some("resources".to_string()));

        assert!(filter.contains("storage_mode = 'resource'"));
        assert!(!filter.contains("group_name"));
        assert!(search_filter.contains("storage_mode = 'resource'"));
        assert!(!search_filter.contains("group_name"));
    }

    #[test]
    fn temp_category_falls_back_to_plain_clipboard_filter() {
        let (filter, search_filter) = category_sql(&Some("temp".to_string()));

        assert!(filter.contains("NOT (storage_mode = 'resource')"));
        assert!(!filter.contains("group_name"));
        assert!(search_filter.contains("NOT (storage_mode = 'resource')"));
        assert!(!search_filter.contains("group_name"));
    }
