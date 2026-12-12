declare global {
  namespace App {
    type AdminSession =
      | {
          status: "authenticated";
          publicId: string;
          token: string;
        }
      | {
          status: "must_change_password";
          token: string;
        };

    type AdminView =
      | {
          status: "authenticated";
          publicId: string;
        }
      | {
          status: "must_change_password";
        };

    interface Locals {
      session: AdminSession | null;
    }
  }
}

export {};
