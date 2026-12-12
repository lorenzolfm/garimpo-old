declare global {
  namespace App {
    type AdminIdentity =
      | {
          mustChangePassword: false;
          publicId: string;
        }
      | {
          mustChangePassword: true;
          publicId: null;
        };

    interface Locals {
      admin: AdminIdentity | null;
      sessionToken: string | null;
    }
  }
}

export {};
