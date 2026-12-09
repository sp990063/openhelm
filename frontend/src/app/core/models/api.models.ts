export interface ValidationFieldError {
  field: string;
  message: string;
}

export interface ApiErrorResponse {
  error: string;
  code: string;
  message: string;
  totp_required?: boolean;
  details?: ValidationFieldError[];
}

export interface PagedResult<T> {
  items: T[];
  total: number;
  page: number;
  page_size: number;
}
