/** A home-directory path that carries a user name: `/home/jsmith/`, `/Users/jsmith/`, `C:\Users\jsmith\`. */
export const HOME_PATH =
  /(?:\/(?:home|Users)\/(?!Shared\b|runner\b|root\b)[A-Za-z0-9._-]{2,}\/|[A-Za-z]:[\\/]+Users[\\/]+(?!Public\b|Default\b)[A-Za-z0-9._ -]{2,}[\\/])/;
