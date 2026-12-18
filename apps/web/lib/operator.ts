// Who operates the site, for the legal notice. The founder fills these in (one line each), or sets the matching
// environment variable on the server. A field left empty is not shown: nothing is invented, and nothing says an entity
// exists when none has been named. Hosting is a fact of the deployment (rented servers), stated in the notice itself.

export interface Operator {
  /** Legal name of the publisher (a company or a person). */
  name: string | null;
  /** Legal form and share capital, for a company. */
  form: string | null;
  /** Registered office or postal address. */
  address: string | null;
  /** Trade register and number. */
  registration: string | null;
  /** VAT number. */
  vat: string | null;
  /** Telephone number. */
  phone: string | null;
  /** Name of the publication director. */
  publicationDirector: string | null;
}

const pick = (env: string | undefined): string | null => (env && env.trim() ? env.trim() : null);

export function operator(): Operator {
  return {
    name: pick(process.env.SWANOMALY_OPERATOR_NAME),
    form: pick(process.env.SWANOMALY_OPERATOR_FORM),
    address: pick(process.env.SWANOMALY_OPERATOR_ADDRESS),
    registration: pick(process.env.SWANOMALY_OPERATOR_REGISTRATION),
    vat: pick(process.env.SWANOMALY_OPERATOR_VAT),
    phone: pick(process.env.SWANOMALY_OPERATOR_PHONE),
    publicationDirector: pick(process.env.SWANOMALY_OPERATOR_DIRECTOR),
  };
}
