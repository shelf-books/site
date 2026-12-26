// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

if (self.document?.querySelector('#swagger-ui')) {
  SwaggerUIBundle({ url: '/openapi.json', dom_id: '#swagger-ui', deepLinking: true });
}
