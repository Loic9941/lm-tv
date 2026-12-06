import { ComponentFixture, TestBed } from '@angular/core/testing';
import { FormsModule } from '@angular/forms';
import { NgbActiveModal, NgbModalModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { RestreamModalComponent } from './restream-modal.component';
import '../testing/tauri-stub';

describe('RestreamModalComponent', () => {
  let component: RestreamModalComponent;
  let fixture: ComponentFixture<RestreamModalComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        FormsModule,
        NgbModalModule,
        // ErrorService dépend de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [RestreamModalComponent],
      providers: [NgbActiveModal],
    })
      .compileComponents();

    fixture = TestBed.createComponent(RestreamModalComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});
