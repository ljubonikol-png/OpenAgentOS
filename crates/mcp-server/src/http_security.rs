use axum::http::{HeaderMap, StatusCode};

pub struct HttpSecurity {
    token: String,
}

impl HttpSecurity {
    pub fn new(token: String) -> Result<Self, String> {
        if token.len() < 32 {
            return Err("HTTP token must contain at least 32 characters".into());
        }
        Ok(Self { token })
    }

    pub fn authorize(&self, headers: &HeaderMap) -> Result<(), StatusCode> {
        if let Some(origin) = headers.get("origin") {
            let origin = origin.to_str().map_err(|_| StatusCode::FORBIDDEN)?;
            if origin != "http://127.0.0.1" && origin != "http://localhost" {
                return Err(StatusCode::FORBIDDEN);
            }
        }
        let value = headers
            .get("authorization")
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let supplied = value.to_str().map_err(|_| StatusCode::UNAUTHORIZED)?;
        let expected = format!("Bearer {}", self.token);
        if supplied != expected {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_missing_token() {
        let security = HttpSecurity::new("a".repeat(32)).unwrap();
        assert_eq!(
            security.authorize(&HeaderMap::new()),
            Err(StatusCode::UNAUTHORIZED)
        );
    }
    #[test]
    fn rejects_invalid_token() {
        let security = HttpSecurity::new("a".repeat(32)).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer invalid".parse().unwrap());
        assert_eq!(security.authorize(&headers), Err(StatusCode::UNAUTHORIZED));
    }
    #[test]
    fn rejects_untrusted_origin() {
        let security = HttpSecurity::new("a".repeat(32)).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("origin", "https://untrusted.example".parse().unwrap());
        assert_eq!(security.authorize(&headers), Err(StatusCode::FORBIDDEN));
    }
    #[test]
    fn accepts_valid_local_request() {
        let security = HttpSecurity::new("a".repeat(32)).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "authorization",
            format!("Bearer {}", "a".repeat(32)).parse().unwrap(),
        );
        assert!(security.authorize(&headers).is_ok());
    }
}
