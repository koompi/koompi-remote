/// <reference types="vite/client" />

interface ImportMetaEnv {
  /**
   * Where "More from KOOMPI" downloads its list (docs/koompi-apps.schema.json).
   * https on koompi.com or a subdomain; unset or empty = built-in list only,
   * no request.
   */
  readonly VITE_KOOMPI_APPS_URL?: string;
  /**
   * Where the KOOMPI products page downloads its list
   * (docs/koompi-products.schema.json). Same rule: https on koompi.com or a
   * subdomain; unset or empty = built-in list only, no request. Products'
   * pictures (version 2) are fetched from this address's server only.
   */
  readonly VITE_KOOMPI_PRODUCTS_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
